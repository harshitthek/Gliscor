"""Sync a fixed set of descriptive labels. CI never reads labels to choose jobs."""

import json
import os
import subprocess
from pathlib import Path
from urllib.parse import quote, urlencode

from pr_checks import APP_NPM, CARGO, TOOLS_NPM, doc_image, select_checks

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


def sync(repo: str, run: dict) -> None:
    # Fork runs may have an empty pull_requests array. Resolve the open PR by source.
    source = run["head_repository"]
    head = f"{source['owner']['login']}:{run['head_branch']}"
    query = urlencode({"state": "open", "base": "main", "head": head})
    for candidate in json.loads(api(f"{repo}/pulls?{query}")):
        if (
            candidate["head"]["sha"] != run["head_sha"]
            or (candidate["head"]["repo"] or {}).get("id") != source["id"]
        ):
            continue
        number = int(candidate["number"])
        endpoint = f"{repo}/pulls/{number}"
        files = api(
            f"{endpoint}/files?per_page=100",
            "--paginate",
            "--jq",
            ".[] | [.filename, .previous_filename] | @json",
        )
        rows = [row for row in files.split("\n") if row]
        paths = [name for row in rows for name in json.loads(row) if name]
        pr = json.loads(api(endpoint))
        if pr["state"] != "open" or pr["base"]["ref"] != "main" or pr["head"]["sha"] != run["head_sha"]:
            continue
        current = {label["name"] for label in pr["labels"]}
        if len(rows) != pr["changed_files"]:
            # GitHub returns at most 3,000 files. Never infer docs-only from a partial list.
            update(repo, number, current, current - {"skip:ci"})
            raise RuntimeError("Incomplete PR file list. Removed any stale skip:ci label.")
        desired = labels_for(paths)
        print(f"PR #{number} managed labels: {', '.join(sorted(desired)) or 'none'}")
        update(repo, number, current, desired)


if __name__ == "__main__":
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    sync("repos/" + os.environ["GITHUB_REPOSITORY"], event["workflow_run"])
