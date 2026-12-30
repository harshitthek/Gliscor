"""Verify the staging folder before Actions archives it, without launching Gliscor."""

import argparse
import hashlib
from pathlib import Path


EXECUTABLES = {
    "slint": "native/target/release/gliscor-slint.exe",
    "tauri": "src-tauri/target/release/gliscor.exe",
}


def verify(root: Path, desktop: str = "slint") -> str:
    folder = root / "portable"
    sources = {
        "Gliscor.exe": root / EXECUTABLES[desktop],
        "README.md": root / "docs/portable.md",
        "LICENSE": root / "LICENSE",
        "THIRD-PARTY-NOTICES.txt": root / "THIRD-PARTY-NOTICES.txt",
    }
    expected = set(sources) | {"SHA256.txt"}
    actual = {path.name for path in folder.iterdir()}
    if actual != expected:
        raise ValueError(f"Missing {sorted(expected - actual)}, unexpected {sorted(actual - expected)}")
    for name in expected:
        path = folder / name
        if path.is_symlink() or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Expected a nonempty regular file at {path}")
    for name, source in sources.items():
        if (folder / name).read_bytes() != source.read_bytes():
            raise ValueError(f"{name} differs from {source}")
    digest = hashlib.sha256((folder / "Gliscor.exe").read_bytes()).hexdigest()
    if (folder / "SHA256.txt").read_text(encoding="ascii").strip().lower() != digest:
        raise ValueError("SHA256.txt does not match Gliscor.exe")
    return digest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--desktop", choices=EXECUTABLES, default="slint")
    args = parser.parse_args()
    digest = verify(Path(__file__).resolve().parents[1], args.desktop)
    print(f"Verified {args.desktop} portable files. Gliscor.exe SHA-256 {digest}")
