"""Verify the staging folder before Actions archives it, without launching Gliscor."""

import hashlib
from pathlib import Path


def verify(root: Path) -> str:
    folder = root / "portable"
    sources = {
        "Gliscor.exe": root / "src-tauri/target/release/gliscor.exe",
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
    print("Verified portable files. Gliscor.exe SHA-256", verify(Path(__file__).resolve().parents[1]))
