"""Compare only frozen Windows Slint frames. The picker motion checks stay separate."""

import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

BASELINES = Path(__file__).parent / "baselines" / "windows-slint"
SIZES = ((640, 490), (920, 630))
STATES = ("preview", "calibration", "zones", "settings", "contrast")


def compare(expected: Image.Image, actual: Image.Image, output: Path) -> str | None:
    """Write evidence only on failure. Never regenerate the reference from the candidate."""
    size = max(expected.width, actual.width), max(expected.height, actual.height)
    if expected.size != actual.size:
        mask = Image.new("L", size, 255)
        mask.paste(0, (0, 0, min(expected.width, actual.width), min(expected.height, actual.height)))
        reason = f"expected {expected.size}, got {actual.size}"
    else:
        delta = ImageChops.difference(expected.convert("RGBA"), actual.convert("RGBA"))
        r, g, b, a = delta.split()
        peak = ImageChops.lighter(ImageChops.lighter(r, g), ImageChops.lighter(b, a))
        # Ignore small rounding differences. Even a thin missing focus ring must count.
        mask = peak.point([0] * 9 + [255] * 247)
        bounds = mask.getbbox()
        if bounds is None:
            return None
        reason = f"{mask.histogram()[255]} changed pixels in {bounds}"

    output.mkdir(parents=True, exist_ok=True)
    expected.save(output / "expected.png")
    actual.save(output / "actual.png")
    diff = Image.new("RGB", size)
    diff.paste(expected.convert("L"))
    diff.paste("#ff0055", mask=mask)
    box = mask.getbbox()
    if box:
        x, y, right, bottom = box
        ImageDraw.Draw(diff).rectangle((x - 3, y - 3, right + 2, bottom + 2), outline="#ff0055", width=2)
    diff.save(output / "difference.png")
    return reason


def verify(captures: Path, output: Path) -> None:
    failures = []
    for width, height in SIZES:
        for state in STATES:
            name = f"{state}-{width}.png"
            case = f"{state}-{width}x{height}"
            try:
                with Image.open(BASELINES / name) as expected, Image.open(captures / name) as actual:
                    if expected.size != (width, height):
                        raise ValueError(f"invalid reference dimensions {expected.size}")
                    reason = compare(expected, actual, output / case)
                    if reason:
                        failures.append(f"{case}: {reason}")
            except (OSError, ValueError) as error:
                failures.append(f"{case}: {error}")
    if failures:
        raise ValueError("Windows Slint visual regressions:\n" + "\n".join(failures))
    print(f"Matched {len(SIZES) * len(STATES)} Windows Slint references")


if __name__ == "__main__":
    verify(Path(sys.argv[1]), Path(sys.argv[2]))
