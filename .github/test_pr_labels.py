"""PR label decisions and API mutations, with no credentials or network."""

import json
import subprocess
import unittest
from unittest.mock import call, patch

from pr_checks import select_checks
from pr_labels import LABELS, labels_for, sync, update

REPO = "repos/test/example"
ENDPOINT = REPO + "/issues/7/labels"
RUN = {
    "head_repository": {"owner": {"login": "contributor"}, "id": 12},
    "head_branch": "work/one&two",
    "head_sha": "current",
    "pull_requests": [],
}


class PullRequestLabels(unittest.TestCase):
    def test_docs_only_keeps_lint_and_spelling_but_packaged_help_requires_windows(self):
        files = ["README.md", "docs/assets/demo.gif", "docs/usage.md"]
        self.assertEqual(labels_for(files), {"docs", "skip:ci"})
        self.assertEqual(select_checks(files, has_nix=False), {"markdown", "spelling"})
        self.assertEqual(labels_for(["docs/portable.md"]), {"docs"})
        self.assertIn("windows", select_checks(["docs/portable.md"], has_nix=False))

    def test_slint_ui_and_dependencies_are_labeled(self):
        self.assertEqual(labels_for(["native/ui/app.slint"]), {"frontend"})
        for path in ("native/Cargo.lock", "crates/gliscor-core/Cargo.lock"):
            self.assertEqual(labels_for([path]), {"backend", "rust", "dependencies"})

    def test_no_skip_for_empty_unknown_or_mixed_changes(self):
        for paths in ([], [""], ["README.md", "new.file"], ["docs/guide.md", "LICENSE"]):
            self.assertNotIn("skip:ci", labels_for(paths))
        paths = [
            "README.md",
            "src-tauri/src/main.rs",
            "frontend/main.tsx",
            ".github/workflows/pr.yml",
            "package-lock.json",
        ]
        self.assertEqual(labels_for(paths), {"docs", "backend", "rust", "frontend", "ci", "dependencies"})

    def test_new_code_clears_skip_without_touching_unmanaged_labels(self):
        files = ["README.md", "frontend/main.tsx"]
        with patch("pr_labels.api", return_value="frontend\n") as api:
            update(REPO, 7, {"docs", "skip:ci", "bug"}, labels_for(files))
        self.assertEqual(
            api.call_args_list,
            [
                call(ENDPOINT + "/skip%3Aci", "--method", "DELETE"),
                call(REPO + "/labels?per_page=100", "--paginate", "--jq", ".[].name"),
                call(ENDPOINT, post={"labels": ["frontend"]}),
            ],
        )
        self.assertIn("windows", select_checks(files, has_nix=False))

    def test_existing_labels_are_unchanged_and_missing_ones_created_on_demand(self):
        with patch("pr_labels.api", return_value="docs\n") as api:
            update(REPO, 7, {"docs", "question"}, {"docs"})
            api.assert_not_called()
            update(REPO, 7, set(), {"docs", "skip:ci"})
        color, description = LABELS["skip:ci"]
        self.assertEqual(
            api.call_args_list[1:],
            [
                call(REPO + "/labels", post={"name": "skip:ci", "color": color, "description": description}),
                call(ENDPOINT, post={"labels": ["docs", "skip:ci"]}),
            ],
        )

    def test_concurrent_creation_must_confirm_the_label_exists(self):
        failure = subprocess.CalledProcessError(1, "gh")
        with patch("pr_labels.api", side_effect=["", failure, failure]) as api:
            with self.assertRaises(subprocess.CalledProcessError):
                update(REPO, 7, set(), {"docs"})
        api.assert_called_with(REPO + "/labels/docs")

    def simulate(self, files, *, sha="current", total=None):
        candidate = {"number": 7, "head": {"sha": "current", "repo": {"id": 12}}}
        pr = {
            "state": "open",
            "base": {"ref": "main"},
            "head": {"sha": sha},
            "changed_files": len(files) if total is None else total,
            "labels": [{"name": "skip:ci"}, {"name": "bug"}],
        }
        rows = "".join(json.dumps(pair) + "\n" for pair in files)
        with patch("pr_labels.api", side_effect=[json.dumps([candidate]), rows, json.dumps(pr)]) as api:
            sync(REPO, RUN)
            self.assertIn("head=contributor%3Awork%2Fone%26two", api.call_args_list[0].args[0])
            self.assertIn("--paginate", api.call_args_list[1].args)

    def test_fork_rename_preserves_old_code_path_and_filename_boundaries(self):
        with patch("pr_labels.update") as write:
            self.simulate([["docs/moved\nfile.md", "src-tauri/src/main.rs"]])
        write.assert_called_once_with(REPO, 7, {"skip:ci", "bug"}, {"docs", "rust", "backend"})

    def test_newer_commit_blocks_a_stale_update(self):
        with patch("pr_labels.update") as write:
            self.simulate([["README.md", None]], sha="newer")
            write.assert_not_called()

    def test_partial_file_list_can_only_clear_skip(self):
        with patch("pr_labels.update") as write:
            with self.assertRaisesRegex(RuntimeError, "Incomplete"):
                self.simulate([["README.md", None]], total=3001)
        write.assert_called_once_with(REPO, 7, {"skip:ci", "bug"}, {"bug"})
