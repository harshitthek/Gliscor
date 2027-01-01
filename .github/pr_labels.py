"""Sync a fixed set of descriptive labels. CI never reads labels to choose jobs."""

import json
import os
import subprocess
import time
from pathlib import Path
from urllib.parse import quote

from pr_checks import APP_NPM, CARGO, TOOLS_NPM, doc_image, select_checks

MAX_ATTEMPTS = 3

LABELS = {
    "docs": ("0075CA", "Documentation or guide images"),
    "skip:ci": ("D4C5F9", "Documentation only. Build and runtime tests are unnecessary."),
    "frontend": ("0E8A16", "Frontend or browser tests"),
    "backend": ("5319E7", "Desktop backend or native tests"),
    "rust": ("000000", "Rust source or Cargo dependencies"),
    "dependencies": ("0366D6", "Dependency manifest or lockfile"),
    "ci": ("1D76DB", "GitHub Actions or CI tooling"),
}


def labels_for(paths: list[str]) -> set[str]:
    labels = set()
    docs_only = bool(paths)
    for path in paths:
        if path.endswith(".md") or doc_image(path):
            labels.add("docs")
            continue
        docs_only = False
        if path.startswith(("frontend/", "tests-web/", "native/ui/")) or path == "tsconfig.json":
            labels.add("frontend")
        if path.startswith("src-tauri/") or path in CARGO or path.endswith(".rs"):
            labels.add("backend")
        if path.endswith(".rs") or path in CARGO:
            labels.add("rust")
        if path in APP_NPM | TOOLS_NPM | CARGO:
            labels.add("dependencies")
        if path.startswith((".github/", "tools/quality/")):
            labels.add("ci")
    # Packaged help still needs a Windows build, even if every path is Markdown.
    if docs_only and select_checks(paths, has_nix=True) <= {"markdown", "spelling"}:
        labels.add("skip:ci")
    return labels


def api(endpoint: str, *args: str, post: dict | None = None) -> str:
    command = ["gh", "api", endpoint, *args]
    if post is not None:
        command.extend(["--method", "POST", "--input", "-"])
        return subprocess.check_output(command, input=json.dumps(post), encoding="utf-8")
    return subprocess.check_output(command, encoding="utf-8")


def update(repo: str, number: int, current: set[str], desired: set[str]) -> None:
    endpoint = f"{repo}/issues/{number}/labels"
    for name in sorted((current & LABELS.keys()) - desired):
        api(f"{endpoint}/{quote(name, safe='')}", "--method", "DELETE")
    missing = sorted(desired - current)
    if not missing:
        return
    existing = set(api(f"{repo}/labels?per_page=100", "--paginate", "--jq", ".[].name").splitlines())
    for name in missing:
        if name not in existing:
            color, description = LABELS[name]
            try:
                api(f"{repo}/labels", post={"name": name, "color": color, "description": description})
            except subprocess.CalledProcessError:
                # Another PR may have created this label at the same time.
                api(f"{repo}/labels/{quote(name, safe='')}")
    api(endpoint, post={"labels": missing})


def changed_paths(endpoint: str, count: int) -> list[str]:
    files = api(
        f"{endpoint}/files?per_page=100",
        "--paginate",
        "--jq",
        ".[] | [.filename, .previous_filename, .status] | @json",
    )
    names: set[str] = set()
    paths: list[str] = []
    for row in files.split("\n"):
        if not row:
            continue
        fields = json.loads(row)
        if not isinstance(fields, list) or len(fields) != 3:
            raise ValueError("Invalid file metadata")
        name, previous, status = fields
        if not isinstance(name, str) or not name or name in names:
            raise ValueError("Missing or repeated filename")
        if not isinstance(status, str) or not status:
            raise ValueError("Missing change type")
        names.add(name)
        paths.append(name)
        if previous is not None or status == "renamed":
            if not isinstance(previous, str) or not previous:
                raise ValueError("Missing rename source")
            paths.append(previous)
    if len(names) != count:  # The files API returns at most 3,000 entries.
        raise ValueError("File count changed or list truncated")
    return paths


def revision(pr: dict) -> tuple[str, str, int] | None:
    if pr["state"] != "open" or pr["base"]["ref"] != "main":
        return None
    return pr["head"]["sha"], pr["base"]["sha"], pr["changed_files"]


def sync_revision(repo: str, number: int, pr: dict, *, final: bool) -> dict | None:
    """Return the next revision to process if the PR moved during this attempt."""
    endpoint = f"{repo}/pulls/{number}"
    start = revision(pr)
    if start is None:
        return None
    try:
        paths = changed_paths(endpoint, pr["changed_files"])
    except subprocess.CalledProcessError:
        if not final:
            raise
        paths = None
    except ValueError:
        paths = None

    pr = json.loads(api(endpoint))
    if revision(pr) != start:
        return pr
    current = {label["name"] for label in pr["labels"]}
    managed = current & LABELS.keys()
    desired = labels_for(paths) if paths is not None else managed - {"skip:ci"}
    if managed != desired:
        update(repo, number, current, desired)
        pr = json.loads(api(endpoint))
        if revision(pr) != start:
            return pr
    if paths is None:
        raise RuntimeError("Incomplete PR file list. Removed any stale skip:ci label.")
    print(f"PR #{number} managed labels: {', '.join(sorted(desired)) or 'none'}")
    return None


def sync(repo: str, number: object) -> None:
    # The event identifies the PR, never the revision to label. A delayed event
    # can replace a newer pending run in the same Actions concurrency group.
    if type(number) is not int or number < 1:
        raise ValueError("Invalid pull request number")
    endpoint = f"{repo}/pulls/{number}"
    pr = None
    for attempt in range(MAX_ATTEMPTS):
        final = attempt == MAX_ATTEMPTS - 1
        try:
            if pr is None:
                pr = json.loads(api(endpoint))
            pr = sync_revision(repo, number, pr, final=final)
        except subprocess.CalledProcessError:
            if final:
                raise
            # A write may have partially succeeded. Fetch labels again before retrying.
            pr = None
            time.sleep(2**attempt)
            continue
        if pr is None:
            return
    if pr is not None and revision(pr) is not None:
        current = {label["name"] for label in pr["labels"]}
        update(repo, number, current, (current & LABELS.keys()) - {"skip:ci"})
        raise RuntimeError("PR kept changing during label sync. Check the next run.")


if __name__ == "__main__":
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    sync("repos/" + os.environ["GITHUB_REPOSITORY"], event["number"])
