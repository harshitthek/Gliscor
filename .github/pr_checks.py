"""Select PR jobs from the merged diff. Keep unfamiliar changes covered."""

import json
import os
import subprocess
from pathlib import Path

QUALITY = {"frontend", "markdown", "python", "rustfmt", "spelling", "nix"}
SCANS = {"actions", "javascript", "python_scan", "rust_scan"}
LINUX = {"linux", "nix_build"}
DESKTOP = LINUX | {"windows", "macos"}
ALL = QUALITY | SCANS | DESKTOP | {"ipc", "engine", "npm_audit", "cargo_audit"}
APP_NPM = {"package.json", "package-lock.json"}
TOOLS_NPM = {"tools/quality/package.json", "tools/quality/package-lock.json"}
CARGO = {f"{folder}/Cargo.{ext}" for folder in ("src-tauri", "native") for ext in ("toml", "lock")}
ENGINE = {
    "src-tauri/build.rs",
    "src-tauri/src/lib.rs",
    "src-tauri/src/calibration.rs",
    "src-tauri/src/gesture.rs",
    "src-tauri/src/preview.rs",
    "src-tauri/src/replay.rs",
}
LINUX_ONLY = {"src-tauri/tauri.linux.conf.json"}
MAC_ONLY = {"src-tauri/tauri.macos.conf.json", "src-tauri/examples/macos_preview.rs"}
WINDOWS_ONLY = {
    "src-tauri/src/config.rs",
    "src-tauri/src/desktop.rs",
    "src-tauri/src/input.rs",
    "src-tauri/src/lifecycle.rs",
    "src-tauri/src/native.rs",
    "src-tauri/src/session.rs",
    "src-tauri/src/output.rs",
    "src-tauri/src/runtime.rs",
    "src-tauri/src/snapshots.rs",
}

# Files outside the source directories that affect the portable app or its checks.
PACKAGING = {
    "LICENSE",
    "THIRD-PARTY-NOTICES.txt",
    "docs/portable.md",
    ".github/check_versions.py",
    ".github/check_portable.py",
    ".github/distribution.py",
    ".github/test_distribution.py",
    ".github/store_test.py",
    ".github/StoreTest.xml",
    ".github/test_portable.py",
    ".github/package_windows.ps1",
}


def doc_image(path: str) -> bool:
    return path.startswith("docs/assets/") and path.endswith((".gif", ".png", ".jpg", ".webp"))


def checks_for(path: str) -> set[str]:
    if path in {".github/pr_checks.py", ".github/test_pr_checks.py", ".github/workflows/pr.yml"}:
        return ALL
    if path.startswith(".github/workflows/"):
        workflows = {
            "labels.yml": {"python"},
            "windows.yml": {"windows", "ipc"},
            "engine.yml": {"engine"},
            "slint-windows.yml": {"windows"},
            "distribution.yml": {"windows", "python", "python_scan"},
            "linux.yml": LINUX,
            "macos.yml": {"macos"},
            "dependencies.yml": {"npm_audit", "cargo_audit"},
            "quality.yml": QUALITY,
            "codeql.yml": SCANS,
        }
        return {"actions"} | workflows.get(path.removeprefix(".github/workflows/"), ALL)
    if path.endswith(".md"):
        return {"markdown", "windows"} if path in PACKAGING else {"markdown"}
    if path.endswith(".nix"):
        return {"nix", "nix_build"}
    if path in APP_NPM:
        return DESKTOP | {"npm_audit", "frontend", "javascript"}
    if path in TOOLS_NPM:
        return {"npm_audit", "frontend", "javascript", "markdown"}
    if path in CARGO:
        targets = {"windows"} if path.startswith("native/") else DESKTOP | {"engine"}
        return targets | {"cargo_audit", "rust_scan", "rustfmt"}
    if path == "src-tauri/examples/gesture_engine.rs":
        return {"engine", "rustfmt", "rust_scan"}
    if path in {".github/gesture_engine.py", ".github/test_gesture_engine.py"}:
        return {"engine", "python", "python_scan"}
    if path in {".github/audit_cargo.py", ".github/test_audit_cargo.py"}:
        return {"cargo_audit", "python", "python_scan"}
    if path in {".github/linux_preview.py", ".github/test_linux_preview.py"}:
        return LINUX | {"python", "python_scan"}
    if path == "rustfmt.toml":
        return {"rustfmt"}
    if path in {".github/pr_labels.py", ".github/test_pr_labels.py"}:
        return {"python", "python_scan"}
    if path == "pyproject.toml":
        return {"python"}
    if path == ".markdownlint-cli2.jsonc":
        return {"markdown"}
    if path in {".prettierrc.json", ".stylelintrc.json", "knip.json"}:
        return {"frontend"}
    if path.startswith("tools/quality/"):
        return {"frontend", "javascript"}
    if path in {"LICENSE", "THIRD-PARTY-NOTICES.txt"}:
        return DESKTOP
    if path in PACKAGING:
        return {"windows", "python", "python_scan"} if path.endswith(".py") else {"windows"}
    if (
        path.startswith(("frontend/", "tests-web/", "benchmarks/ipc/", "src-tauri/", "native/"))
        or path == "tsconfig.json"
    ):
        jobs = DESKTOP.copy()
        if path in LINUX_ONLY:
            jobs = LINUX.copy()
        elif path in MAC_ONLY:
            jobs = {"macos"}
        elif path == "src-tauri/src/simulated.rs":
            jobs.discard("windows")
        elif (
            path in WINDOWS_ONLY
            or path.startswith("native/")
            or path.startswith(
                (
                    "src-tauri/src/input/",
                    "src-tauri/src/output/",
                    "src-tauri/src/runtime/",
                    "src-tauri/src/session/",
                    "src-tauri/tests/common/reader.rs",
                    "src-tauri/tests/level_reader.rs",
                    "benchmarks/ipc/",
                )
            )
            or (path.startswith("tests-web/") and path != "tests-web/swipes.json")
        ):
            jobs = {"windows"}
        if path.startswith("benchmarks/ipc/"):
            jobs.add("ipc")
        if path in ENGINE or path.startswith(("src-tauri/src/gesture/", "src-tauri/src/replay/")):
            jobs.add("engine")
        if path.endswith(".py"):
            jobs.update({"python", "python_scan"})
        elif path.endswith(".rs"):
            jobs.update({"rustfmt", "rust_scan"})
        elif path.endswith((".ts", ".tsx", ".js", ".mjs", ".jsx", ".html", "tsconfig.json")):
            jobs.update({"frontend", "javascript"})
        elif path.endswith(".css"):
            jobs.add("frontend")
        return jobs
    if doc_image(path):
        return set()
    if path.startswith(".github/ISSUE_TEMPLATE/") or path in {
        "_typos.toml",
        ".github/dependabot.yml",
    }:
        return set()
    return ALL


def select_checks(paths: list[str], *, has_nix: bool) -> set[str]:
    selected = set()
    for path in paths:
        selected.update(checks_for(path))
        if not path.startswith("docs/assets/") and path not in {
            "package-lock.json",
            "tools/quality/package-lock.json",
            "src-tauri/Cargo.lock",
            "native/Cargo.lock",
            "THIRD-PARTY-NOTICES.txt",
        }:
            selected.add("spelling")
    if not has_nix:
        selected.difference_update({"nix", "nix_build"})
    return selected


def main() -> None:
    # The first parent of GitHub's test merge is the PR base. Include both sides
    # of renames and handle spaces, newlines and non-UTF-8 names without shell parsing.
    diff = subprocess.check_output(
        ["git", "diff", "--name-only", "-z", "--no-renames", "HEAD^1", "HEAD", "--"]
    )
    paths = [os.fsdecode(path) for path in diff.split(b"\0") if path]
    has_nix = bool(subprocess.check_output(["git", "ls-files", "--", "*.nix"]))
    selected = select_checks(paths, has_nix=has_nix)
    plan = {job: job in selected for job in sorted(ALL)}
    with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
        print("checks=" + json.dumps(plan), file=output)
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a", encoding="utf-8") as summary:
        print(f"### CI selection for {len(paths)} changed paths\n", file=summary)
        print("**Run**", ", ".join(sorted(selected)) or "none", file=summary)
        print("\n**Skip**", ", ".join(sorted(ALL - selected)) or "none", file=summary)


if __name__ == "__main__":
    main()
