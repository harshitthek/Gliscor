"""Fail before the Windows build if a package or lockfile version was missed."""

import json
import tomllib
from pathlib import Path


def verify(root: Path) -> str:
    def manifest(path: str) -> dict:
        return json.loads((root / path).read_text(encoding="utf-8"))

    def cargo(path: str) -> dict:
        return tomllib.loads((root / path).read_text(encoding="utf-8"))

    def locked_version(path: str, name: str) -> str:
        local = [p for p in cargo(path)["package"] if p["name"] == name and "source" not in p]
        if len(local) != 1:
            raise ValueError(f"Expected one local {name} entry in {path}")
        return local[0]["version"]

    frontend = manifest("package.json")
    version = frontend["version"]
    if not isinstance(version, str) or not version.strip():
        raise ValueError("Missing package.json version")
    npm = manifest("package-lock.json")
    package = cargo("src-tauri/Cargo.toml")["package"]
    slint = cargo("native/Cargo.toml")["package"]
    core = cargo("crates/gliscor-core/Cargo.toml")["package"]
    desktop = manifest("src-tauri/tauri.conf.json")
    name = desktop["productName"]
    if not isinstance(name, str) or not name.strip():
        raise ValueError("Missing productName in tauri.conf.json")
    if desktop["app"]["windows"][0]["title"] != name:
        raise ValueError("The main window title must match productName")
    for source, record in (
        ("package.json", frontend),
        ("package-lock.json", npm),
        ("npm root package", npm["packages"][""]),
        ("Cargo.toml", package),
    ):
        if record["name"] != name.lower():
            raise ValueError(f"{source} must use the package name {name.lower()!r}")
    if slint["name"] != f"{name.lower()}-slint":
        raise ValueError("Unexpected Slint package name")
    if core["name"] != f"{name.lower()}-core":
        raise ValueError("Unexpected gesture library name")
    versions = {
        "package-lock.json": npm["version"],
        "package-lock.json root package": npm["packages"][""]["version"],
        "tauri.conf.json": desktop["version"],
        "Cargo.toml": package["version"],
        "src-tauri/Cargo.lock": locked_version("src-tauri/Cargo.lock", package["name"]),
        "native/Cargo.toml": slint["version"],
        "native/Cargo.lock desktop": locked_version("native/Cargo.lock", slint["name"]),
        "crates/gliscor-core/Cargo.toml": core["version"],
    }
    for project in ("src-tauri", "native", "crates/gliscor-core"):
        lock = f"{project}/Cargo.lock"
        versions[f"{lock} core"] = locked_version(lock, core["name"])
    for source, value in versions.items():
        if value != version:
            raise ValueError(f"{source} has {value!r}, expected {version!r} from package.json")
    return version


if __name__ == "__main__":
    print("Verified package names and version", verify(Path(__file__).resolve().parents[1]))
