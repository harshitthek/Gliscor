"""Pack an unsigned test MSIX and compare the SDK round trip with the Slint ZIP."""

import hashlib
import os
import shutil
import struct
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile

LOGOS = {"StoreLogo.png": 50, "Square44x44Logo.png": 44, "Square150x150Logo.png": 150}
MANIFEST = Path(__file__).with_name("StoreTest.xml")
PAYLOAD = ("Gliscor.exe", "LICENSE", "THIRD-PARTY-NOTICES.txt")


def stage(folder: Path, icons: Path, target: Path) -> None:
    archives = list(folder.glob("Gliscor-v*-Slint-Windows-x64.zip"))
    if len(archives) != 1:
        raise ValueError("Expected exactly one Slint ZIP")
    archive = archives[0]
    checksum = hashlib.sha256(archive.read_bytes()).hexdigest()
    lines = (folder / "SHA256SUMS.txt").read_text(encoding="ascii").splitlines()
    if lines.count(f"{checksum}  {archive.name}") != 1:
        raise ValueError("Slint ZIP checksum mismatch")
    with ZipFile(archive) as package:
        if sorted(package.namelist()) != sorted((*PAYLOAD, "SHA256.txt", "README.md")):
            raise ValueError("Unexpected portable layout")
        exe_hash = hashlib.sha256(package.read("Gliscor.exe")).hexdigest()
        if package.read("SHA256.txt").decode("ascii").strip().lower() != exe_hash:
            raise ValueError("Gliscor.exe checksum mismatch")
        target.mkdir()
        for name in PAYLOAD:
            (target / name).write_bytes(package.read(name))
    shutil.copyfile(MANIFEST, target / "AppxManifest.xml")
    (target / "Assets").mkdir()
    for name, size in LOGOS.items():
        image = (icons / name).read_bytes()
        if not image.startswith(b"\x89PNG\r\n\x1a\n") or image[16:24] != struct.pack(">II", size, size):
            raise ValueError(f"Wrong dimensions for {name}")
        (target / "Assets" / name).write_bytes(image)


def compare(original: Path, unpacked: Path) -> None:
    for file in original.rglob("*"):
        if file.is_file():
            name = file.relative_to(original)
            if (unpacked / name).read_bytes() != file.read_bytes():
                raise ValueError(f"MSIX changed {name}")


def pack() -> None:
    sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
    tool = max(sdk.glob("10.0.*/x64/makeappx.exe"), key=lambda p: tuple(map(int, p.parts[-3].split("."))))
    output = Path.cwd() / "Gliscor-Slint-test-x64.msix"
    with TemporaryDirectory(dir=Path.cwd()) as work:
        source = Path(work) / "payload"
        unpacked = Path(work) / "unpacked"
        stage(Path("distribution"), Path("src-tauri/icons"), source)
        candidate = Path(work) / output.name
        subprocess.run([tool, "pack", "/d", source, "/p", candidate], check=True)
        subprocess.run([tool, "unpack", "/p", candidate, "/d", unpacked], check=True)
        compare(source, unpacked)
        candidate.rename(output)
    print(f"Verified unsigned packaging test {output.name} {hashlib.sha256(output.read_bytes()).hexdigest()}")


if __name__ == "__main__":
    pack()
