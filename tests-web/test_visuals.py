"""Exercise the screenshot check on real controls without a touchpad or a running app."""

import shutil
import unittest
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory

from PIL import Image
from playwright.sync_api import expect, sync_playwright

from desktop_ui import BRIDGE, ORIGIN, serve
from visuals import BASELINES, SIZES, compare, verify


class VisualRegression(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.evidence = self.folder / "failures"

    def test_unchanged_frames_pass_twice_without_writing_evidence(self):
        actual = self.folder / "actual"
        shutil.copytree(BASELINES, actual)
        for _ in range(2):
            verify(actual, self.evidence)
        self.assertFalse(self.evidence.exists())

    def test_clipped_meter_and_focus_ring_produce_separate_evidence(self):
        actual = self.folder / "actual"
        shutil.copytree(BASELINES, actual)
        # Remove the bottom of the left meter and the top of the focused settings ring.
        cases = [
            ("preview", 640, 490, (50, 210, 105, 217), "#eeeeea"),
            ("contrast", 920, 630, (810, 20, 826, 24), "white"),
        ]
        for state, width, _, box, color in cases:
            path = actual / f"{state}-{width}.png"
            with Image.open(path) as source:
                clipped = source.copy()
            clipped.paste(color, box)
            clipped.save(path)

        with self.assertRaises(ValueError) as caught:
            verify(actual, self.evidence)
        for state, width, height, _, _ in cases:
            name = f"{state}-{width}x{height}"
            self.assertIn(name, str(caught.exception))
            output = self.evidence / name
            for role, source_dir in (("expected", BASELINES), ("actual", actual)):
                with (
                    Image.open(output / f"{role}.png") as saved,
                    Image.open(source_dir / f"{state}-{width}.png") as source,
                ):
                    self.assertEqual(saved.tobytes(), source.tobytes())
            with Image.open(output / "difference.png") as diff:
                self.assertEqual(diff.size, (width, height))
                self.assertIn((255, 0, 85), diff.getdata())

    def test_missing_frame_fails_even_if_the_other_nine_match(self):
        actual = self.folder / "actual"
        shutil.copytree(BASELINES, actual)
        (actual / "zones-640.png").unlink()
        with self.assertRaisesRegex(ValueError, "zones-640x490"):
            verify(actual, self.evidence)

    def test_resized_frame_shows_missing_and_extra_strips_and_changes_inside_overlap(self):
        expected = Image.new("RGB", (24, 20), "white")
        actual = Image.new("RGB", (20, 24), "white")
        actual.putpixel((5, 5), (0, 0, 0))
        self.assertIsNotNone(compare(expected, actual, self.evidence))
        with Image.open(self.evidence / "difference.png") as diff:
            self.assertEqual(diff.size, (24, 24))
            for point in ((5, 5), (23, 5), (5, 23)):
                self.assertEqual(diff.getpixel(point), (255, 0, 85))
            self.assertEqual(diff.getpixel((12, 12)), (255, 255, 255))
            self.assertEqual(diff.getpixel((23, 23)), (0, 0, 0))

    def test_wrong_size_and_alpha_changes_are_visible(self):
        original = Image.new("RGBA", (20, 20), "white")
        self.assertIsNotNone(compare(original, original.crop((0, 0, 19, 20)), self.evidence))
        candidate = original.copy()
        candidate.putpixel((4, 5), (255, 255, 255, 247))
        self.assertIsNone(compare(original, candidate, self.evidence))
        candidate.putpixel((4, 5), (255, 255, 255, 246))
        self.assertIsNotNone(compare(original, candidate, self.evidence))

    def test_edge_clipped_label_keeps_its_name_but_fails_the_pixel_check(self):
        # Compare Edge only against itself. Never substitute Slint pixels or another OS's fonts.
        with sync_playwright() as pw:
            browser = pw.chromium.launch(channel="msedge", headless=True)
            for width, height in SIZES:
                with self.subTest(width=width):
                    page = browser.new_page(
                        viewport={"width": width, "height": height},
                        device_scale_factor=1,
                        reduced_motion="reduce",
                    )
                    page.route("**/*", serve)
                    page.add_init_script(BRIDGE + "\nstate.live = false;")
                    page.goto(ORIGIN)
                    button = page.get_by_role("button", name="Calibrate", exact=True)
                    expect(button).to_be_enabled()
                    page.evaluate("document.fonts.ready")

                    def snapshot() -> Image.Image:
                        data = page.screenshot(animations="disabled", caret="hide")
                        with Image.open(BytesIO(data)) as frame:
                            return frame.convert("RGB")

                    original = snapshot()
                    self.assertIsNone(compare(original, snapshot(), self.evidence))
                    page.add_style_tag(content=".calibrate { clip-path: inset(0 50% 0 0) }")
                    expect(button).to_be_visible()
                    self.assertIsNotNone(compare(original, snapshot(), self.evidence))
                    self.assertEqual(page.evaluate("writes"), [])
                    page.close()
            browser.close()


if __name__ == "__main__":
    unittest.main(verbosity=2)
