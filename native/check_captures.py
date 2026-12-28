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
        for page in PAGES[1:]:
            control = {"cursor": "settings", "shortcut": "zones", "trial": "calibration"}.get(page, "preview")
            difference = ImageChops.difference(pictures[page], pictures[control])
            if not difference.getbbox():
                raise ValueError(f"{page} never changed from {control} at {width}")
        print(f"Checked {len(PAGES)} Slint states at {width} x {height}")


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
