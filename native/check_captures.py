"""Check geometry and visible transitions independently of the Slint controller."""

import sys
from pathlib import Path

from PIL import Image, ImageChops

PAGES = (
    "preview",
    "swipe",
    "live",
    "settings",
    "cursor",
    "calibration",
    "zones",
    "contrast",
    "help",
    "trial",
    "shortcut",
    "contact",
    "multitouch",
)


def verify_pad(image: Image.Image) -> None:
    width, height = image.size
    y = 170 if width == 640 else 240
    middle = image.crop((width // 2 - 40, y, width // 2 + 40, y + 45))
    if min(middle.convert("L").tobytes()) >= 110:
        raise ValueError("Touchpad is missing")
    # Require both the central contours and real orange segments on both sides.
    left, right = (151, 489) if width == 640 else (206, 714)
    for start, end in ((left + 5, left + 40), (left + 55, right - 55), (right - 40, right - 5)):
        region = image.crop((start, 91, end, height - 160))
        pixels = iter(region.tobytes())
        orange = sum(
            1 for r, g, b in zip(pixels, pixels, pixels, strict=True) if r > 180 and g < 156 and b < 115
        )
        if orange < 45:
            raise ValueError(f"Missing orange detail between x={start} and {end}")
    for point in ((5, 5), (width - 5, 5), (5, height - 5), (width - 5, height - 5)):
        pixel = image.getpixel(point)
        if not isinstance(pixel, tuple) or not 195 <= pixel[0] <= 249:
            raise ValueError(f"Clipped or blank background at {point}")


def verify_controls(image: Image.Image) -> None:
    # A flat fill loses the paper texture even when its average colour is correct.
    x = image.width // 2
    paper = image.crop((x - 18, 5, x + 18, 15)).convert("L").tobytes()
    if max(paper) - min(paper) < 3:
        raise ValueError(f"Missing header texture at {image.width}")
    # These regions cover the reset icon and the right-aligned width readout.
    # A missing symbol or a centered value otherwise passes whole-screen tests.
    boxes = (
        ((408, 335, 441, 361), (230, 373, 269, 393))
        if image.width == 640
        else ((464, 450, 489, 474), (350, 494, 384, 514))
    )
    for name, box in zip(("edge reset", "width readout"), boxes, strict=True):
        if sum(v < 155 for v in image.crop(box).convert("L").tobytes()) < 9:
            raise ValueError(f"Missing {name} at {image.width}")


def verify_shortcut(image: Image.Image) -> None:
    # The shortcut must be readable against its dark inset, even in the small window.
    x, y = image.width // 2, image.height // 2
    panel = image.crop((x - 175, y - 94, x + 175, y - 46))
    if sum(v < 65 for v in panel.convert("L").tobytes()) < panel.width * panel.height * 0.8:
        raise ValueError(f"Missing shortcut panel at {image.width}")
    pixels = iter(panel.tobytes())
    if (
        sum(r > 210 and 120 < g < 200 and b < 155 for r, g, b in zip(pixels, pixels, pixels, strict=True))
        < 50
    ):
        raise ValueError(f"Missing shortcut text at {image.width}")
    # Shift is checked in this fixture. Check the square, not the orange chord above it.
    tick = iter(image.crop((x + 140, y + 11, x + 160, y + 32)).tobytes())
    if sum(r > 200 and g < 140 and b < 100 for r, g, b in zip(tick, tick, tick, strict=True)) < 100:
        raise ValueError(f"Missing orange Shift checkbox at {image.width}")


def verify_trial_position(preview: Image.Image, trial: Image.Image) -> None:
    # Applying calibration changes strip width. It must not move the pad vertically.
    def bounds(image: Image.Image) -> tuple[int, int]:
        x = image.width // 2
        top, end = (80, 310) if image.width == 640 else (90, 425)
        column = image.crop((x, top, x + 1, end)).convert("L").tobytes()
        dark = [y for y, value in enumerate(column, top) if value < 100]
        if not dark:
            raise ValueError(f"Missing pad at {image.width}")
        return dark[0], dark[-1]

    if bounds(preview) != bounds(trial):
        raise ValueError(f"Pad shifted after calibration at {preview.width}")


def verify_compact(settings: Image.Image, trial: Image.Image) -> None:
    # The last word in the Remember Live note wraps onto a line of its own.
    if sum(v < 155 for v in settings.crop((75, 373, 147, 390)).convert("L").tobytes()) < 20:
        raise ValueError("Clipped Remember Live note")
    # The calibration summary must sit above the footer, clear of the dividing line.
    if sum(v < 155 for v in trial.crop((20, 411, 280, 430)).convert("L").tobytes()) < 50:
        raise ValueError("Missing calibration summary")
    if sum(v < 155 for v in trial.crop((20, 436, 620, 443)).convert("L").tobytes()) > 10:
        raise ValueError("Calibration text overlaps the footer")


def verify(folder: Path) -> None:
    for width, height in ((640, 490), (920, 630)):
        pictures = {}
        for page in PAGES:
            with Image.open(folder / f"{page}-{width}.png") as picture:
                if picture.size != (width, height):
                    raise ValueError(f"Unexpected {page} size {picture.size}")
                pictures[page] = picture.convert("RGB")
        verify_pad(pictures["preview"])
        verify_controls(pictures["preview"])
        verify_trial_position(pictures["preview"], pictures["trial"])
        if width == 640:
            verify_compact(pictures["settings"], pictures["trial"])
        verify_shortcut(pictures["shortcut"])
        for page in PAGES[1:]:
            control = {"cursor": "settings", "shortcut": "zones", "trial": "calibration"}.get(page, "preview")
            difference = ImageChops.difference(pictures[page], pictures[control])
            if not difference.getbbox():
                raise ValueError(f"{page} never changed from {control} at {width}")
        print(f"Checked {len(PAGES)} Slint states at {width} x {height}")


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
