"""Collect exact Windows archives without unpacking, executing or rewriting them."""

import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

REPO = "harshitthek/Gliscor"
TAG_COMMIT = "de75ad9d27878e0750cc9af13c51bd4c265583b5"
PUBLISHED = {
    "Gliscor-v0.2-Slint-Windows-x64.zip": "a6dd8238e083f19082403edbcfdcc911dd027cc47a7526bb84fefbdde08c0f78",
    "Gliscor-v0.2-Tauri-Windows-x64.zip": "acf189ef23ec692fa4e9302af313abeb9d0e19cddef429673e03b4e3b88895f5",
}
ARTIFACTS = {"Slint": "Gliscor-Windows-x64", "Tauri": "Gliscor-Tauri-Windows-x64"}


def gh_api(path: str) -> bytes:
    return subprocess.check_output(["gh", "api", f"repos/{REPO}/{path}"])


def collect_published(folder: Path) -> dict[str, str]:
    tag = json.loads(gh_api("git/ref/tags/v0.2"))["object"]
    if tag["type"] != "commit" or tag["sha"] != TAG_COMMIT:
        raise ValueError("Unexpected v0.2 tag target")
    subprocess.run(
        [
            "gh",
            "release",
            "download",
            "v0.2",
            "--repo",
            REPO,
            "--dir",
            str(folder),
            *[part for name in [*PUBLISHED, "SHA256SUMS.txt"] for part in ("--pattern", name)],
        ],
        check=True,
    )
    return PUBLISHED


def collect_build(folder: Path, version: str) -> dict[str, str]:
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Expected a numeric release version")
    run = os.environ["GITHUB_RUN_ID"]
    records = json.loads(gh_api(f"actions/runs/{run}/artifacts"))["artifacts"]
    expected = {}
    for desktop, name in ARTIFACTS.items():
        matches = [record for record in records if record["name"] == name]
        if len(matches) != 1 or matches[0]["expired"]:
            raise ValueError(f"Expected one available {name} artifact")
        record = matches[0]
        filename = f"Gliscor-v{version}-{desktop}-Windows-x64.zip"
        expected[filename] = record["digest"].removeprefix("sha256:")
        (folder / filename).write_bytes(gh_api(f"actions/artifacts/{int(record['id'])}/zip"))
    return expected


def verify(folder: Path, expected: dict[str, str], *, published: bool) -> None:
    names = set(expected)
    if published:
        names.add("SHA256SUMS.txt")
    if {path.name for path in folder.iterdir()} != names or len(expected) != 2:
        raise ValueError("Expected exactly the two Windows ZIPs and any original checksums")
    checksums = ""
    for name, digest in expected.items():
        data = (folder / name).read_bytes()
        if not data or hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"Unexpected digest for {name}")
        checksums += f"{digest}  {name}\n"
    path = folder / "SHA256SUMS.txt"
    if published:
        if path.read_bytes() != checksums.encode("ascii"):
            raise ValueError("Published checksums differ from the verified archives")
    else:
        path.write_bytes(checksums.encode("ascii"))


if __name__ == "__main__":
    output = Path("distribution")
    output.mkdir()
    source = sys.argv[1]
    if source == "published-v0.2":
        hashes = collect_published(output)
    elif source == "build":
        hashes = collect_build(output, json.loads(Path("package.json").read_bytes())["version"])
    else:
        raise ValueError("Unknown distribution source")
    verify(output, hashes, published=source == "published-v0.2")
