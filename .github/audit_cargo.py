"""Audit the lockfile, checking one impossible cross-platform dependency path."""

import json
import subprocess


def audit_args(metadata: dict) -> list[str]:
    # Cargo.lock combines all platforms. Only accept the exact two normal
    # dependency edges below, including their direction and target conditions.
    graph = metadata["resolve"]
    packages = metadata["packages"]

    def parents(child: str) -> list[tuple[str, list[dict]]]:
        return [
            (node["id"], dep["dep_kinds"])
            for node in graph["nodes"]
            for dep in node["deps"]
            if dep["pkg"] == child
        ]

    plugin = [p for p in packages if p["name"] == "tauri-plugin-single-instance"]
    zbus = [p for p in packages if p["name"] == "zbus"]
    if (
        len(plugin) == len(zbus) == 1
        and plugin[0]["version"] == "2.5.5"
        and zbus[0]["version"] == "5.19.0"
        and parents(plugin[0]["id"]) == [(graph["root"], [{"kind": None, "target": "cfg(windows)"}])]
        and parents(zbus[0]["id"])
        == [(plugin[0]["id"], [{"kind": None, "target": 'cfg(target_os = "linux")'}])]
    ):
        return ["--ignore", "RUSTSEC-2026-0724"]
    return []


if __name__ == "__main__":
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--all-features", "--format-version", "1"]
    )
    args = audit_args(json.loads(metadata))
    if args:
        print(
            "RUSTSEC-2026-0724 excluded. The Windows-only plugin depends on zbus only on Linux.", flush=True
        )
    subprocess.run(["cargo", "audit", *args], check=True)
