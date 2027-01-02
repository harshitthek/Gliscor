"""Opt-in, report-only text-contract comparison against frozen Gliscor screenshots."""

import argparse
import hashlib
import io
import json
import shutil
import subprocess
from pathlib import Path
from typing import Any

from PIL import Image
from visuals import BASELINES, compare

# Verified public baseline blobs at Gliscor commit e337483419c004f8973f0ae3c6d2ae1156c94bf9.
CASES = (
    (
        "clip-calibrate",
        "preview-640.png",
        "5c613873c6cbecc74492025d110a19a0faf0a1c5",
        "Calibrate",
        (337, 333, 67, 27),
        (370, 338, 403, 355),
        "mask",
        None,
    ),
    (
        "truncate-status",
        "calibration-640.png",
        "e5bf7082c16ebca83a3e8798a7d79d7ca6ce49de",
        "Touchpad connected",
        (208, 20, 133, 26),
        (302, 25, 340, 43),
        "mask",
        None,
    ),
    (
        "low-contrast-sensitivity",
        "contrast-640.png",
        "1e74215d41e76498dea745c5d3f8c2a6ab327d5b",
        "Sensitivity",
        (284, 367, 75, 28),
        (284, 367, 359, 395),
        "blend",
        4.5,
    ),
)


def git_blob(data: bytes) -> str:
    return hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest()


def verify(
    node: str, sdk: Path, image: Path, label: str, region: tuple[int, ...], contrast: float | None
) -> dict[str, Any]:
    contrast_args = ["--min-contrast", str(contrast)] if contrast is not None else []
    # A fixed Node executable and subcommand, with separate arguments and no shell.
    # The operator deliberately selects a trusted local SDK; images supply no command arguments.
    process = subprocess.run(
        [
            "node",
            "--",
            str(sdk),
            "verify",
            str(image),
            "--expect",
            label,
            "--exact",
            "--region",
            ",".join(map(str, region)),
            "--json",
            *contrast_args,
        ],
        executable=node,
        shell=False,
        capture_output=True,
        text=True,
        timeout=90,
        check=False,
    )
    try:
        result = json.loads(process.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError(f"Unexpected CLI output (exit {process.returncode}): {process.stderr}") from error
    if process.returncode not in (0, 1) or not isinstance(result, dict):
        raise RuntimeError(f"RenderCheck execution error (exit {process.returncode}): {process.stderr}")
    if result.get("pass") is not (process.returncode == 0):
        raise RuntimeError("RenderCheck result disagrees with exit code")
    return {"exit": process.returncode, "result": result}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baselines", type=Path, default=BASELINES)
    parser.add_argument("--sdk-cli", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True, help="New output directory outside the repository")
    args = parser.parse_args()
    sdk = args.sdk_cli.resolve(strict=True)
    node = shutil.which("node")
    if node is None or not sdk.is_file():
        parser.error("A trusted Node executable and SDK CLI file are required")
    baselines = args.baselines.resolve(strict=True)
    output = args.out.resolve()
    repo_root = Path(__file__).resolve().parents[1]
    if output.is_relative_to(repo_root) or output.is_relative_to(baselines):
        parser.error("--out must be outside the repository and baseline directory")
    snapshots: dict[str, bytes] = {}
    for _, filename, sha, *_ in CASES:
        data = (baselines / filename).read_bytes()
        if git_blob(data) != sha:
            parser.error(f"Baseline blob mismatch: {filename}; use the pinned revision")
        snapshots[filename] = data
    # Never overwrite a previous report or a baseline.
    output.mkdir(mode=0o700, parents=True, exist_ok=False)
    rows = []
    for name, filename, _, label, region, mutation, kind, contrast in CASES:
        data = snapshots[filename]
        source = output / f"{name}-original.png"
        with source.open("xb") as snapshot:
            snapshot.write(data)
        with Image.open(io.BytesIO(data)) as frame:
            original = frame.convert("RGBA")
        altered = original.copy()
        if kind == "mask":
            x, y, _, _ = mutation
            pixel = original.getpixel((x, y - 3))
            if not isinstance(pixel, tuple):
                raise ValueError("Expected an RGBA pixel")
            altered.paste(pixel, mutation)
        else:
            crop = original.crop(mutation)
            altered.paste(Image.blend(crop, Image.new("RGBA", crop.size, "white"), 0.72), mutation)
        mutant = output / f"{name}-mutant.png"
        altered.save(mutant)
        cases = (
            ("original", original, original, source),
            ("mutated", original, altered, mutant),
            ("restored", original, original, source),
            # Hypothetical bad-reference control, never an actual baseline update.
            ("incorrect-reference", altered, altered, mutant),
        )
        for role, reference, candidate, path in cases:
            reason = compare(reference, candidate, output / name / role)
            row: dict[str, Any] = {
                "case": name,
                "role": role,
                "baseline": filename,
                "expected": label,
                "region": list(region),
                "contrast_minimum": contrast,
                "pixel_check": "pass" if reason is None else "fail",
                "pixel_reason": reason,
                "rendercheck": verify(node, sdk, path, label, region, contrast),
            }
            rows.append(row)
            print(name, role, row["pixel_check"], row["rendercheck"]["exit"], flush=True)
    (output / "results.json").write_text(json.dumps(rows, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
