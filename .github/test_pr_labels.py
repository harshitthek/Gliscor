"""PR label decisions and API mutations, with no credentials or network."""

import json
import re
import subprocess
import unittest
from pathlib import Path
from unittest.mock import call, patch

from pr_checks import select_checks
from pr_labels import LABELS, labels_for, sync, update

REPO = "repos/test/example"
ENDPOINT = REPO + "/issues/7/labels"
DOC = '["README.md",null,"modified"]'
CODE = '["frontend/main.tsx",null,"modified"]'


def details(
    sha, labels=("bug", "skip:ci"), *, base="base", ref="main", state="open", total=1, mergeable=None
):
    return json.dumps(
        {
            "state": state,
            "mergeable": mergeable,
            "base": {"ref": ref, "sha": base},
            "head": {"sha": sha, "repo": {"fork": True}, "ref": "work/one&two"},
            "changed_files": total,
            "labels": [{"name": name} for name in labels],
        }
    )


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

    def test_conflicting_fork_rename_and_resolution(self):
        # Same PR number throughout, even when GitHub cannot create a test merge.
        current = {"bug"}
        states = [
            ("first", True, ["docs/manual.md", None, "added"], {"docs", "skip:ci"}),
            (
                "conflict",
                False,
                ["docs/moved\nfile.md", "src-tauri/src/main.rs", "renamed"],
                {"docs", "backend", "rust"},
            ),
            ("resolved", True, ["docs/manual.md", None, "modified"], {"docs", "skip:ci"}),
        ]
        for sha, mergeable, row, expected in states:
            with self.subTest(sha=sha):
                pr = details(sha, current, mergeable=mergeable)
                with patch("pr_labels.api", side_effect=[pr, json.dumps(row), pr, pr]) as api:
                    with patch("pr_labels.update") as write:
                        sync(REPO, 7)
                    self.assertEqual(api.call_args_list[0], call(REPO + "/pulls/7"))
                    self.assertIn("--paginate", api.call_args_list[1].args)
                    write.assert_called_once_with(REPO, 7, current, expected)
                current = {"bug"} | expected

    def test_head_or_base_changes_during_pagination_retry_with_current_files(self):
        for new in [details("new"), details("same", base="updated")]:
            with self.subTest(new=new):
                replies = [details("same"), DOC, new, CODE, new, new]
                with patch("pr_labels.api", side_effect=replies), patch("pr_labels.update") as write:
                    sync(REPO, 7)
                write.assert_called_once_with(REPO, 7, {"skip:ci", "bug"}, {"frontend"})

    def test_head_moves_while_writing_labels(self):
        old = details("old", {"bug"})
        new = details("new", {"bug", "docs", "skip:ci"})
        replies = [old, DOC, old, new, CODE, new, new]
        with patch("pr_labels.api", side_effect=replies), patch("pr_labels.update") as write:
            sync(REPO, 7)
        self.assertEqual(
            write.call_args_list,
            [
                call(REPO, 7, {"bug"}, {"docs", "skip:ci"}),
                call(REPO, 7, {"bug", "docs", "skip:ci"}, {"frontend"}),
            ],
        )

    def test_repeated_head_changes_drop_only_the_skip_marker(self):
        replies = [details("start"), DOC, details("v1"), DOC, details("v2"), DOC, details("v3")]
        with patch("pr_labels.api", side_effect=replies), patch("pr_labels.update") as write:
            with self.assertRaisesRegex(RuntimeError, "kept changing"):
                sync(REPO, 7)
        write.assert_called_once_with(REPO, 7, {"skip:ci", "bug"}, set())

    def test_invalid_numbers_never_reach_github(self):
        for number in (None, "", 0, -1, True, "7"):
            with self.subTest(number=number), patch("pr_labels.api") as request:
                with self.assertRaisesRegex(ValueError, "Invalid pull request number"):
                    sync(REPO, number)
                request.assert_not_called()

    def test_retarget_or_close_during_calculation_never_writes(self):
        for new in [details("same", ref="other"), details("same", state="closed")]:
            with (
                patch("pr_labels.api", side_effect=[details("same"), DOC, new]),
                patch("pr_labels.update") as write,
            ):
                sync(REPO, 7)
            write.assert_not_called()

    def test_partial_or_invalid_file_list_can_only_clear_skip(self):
        for rows, total in [
            (DOC, 3001),
            ("", 1),
            ("not json", 1),
            (DOC + "\n" + DOC, 2),
            ('[null,null,"modified"]', 1),
            ('["docs/new.md",null,null]', 1),
            ('["docs/new.md",null,"renamed"]', 1),
        ]:
            pr = details("head", {"docs", "skip:ci", "bug"}, total=total)
            with self.subTest(rows=rows), patch("pr_labels.api", side_effect=[pr, rows, pr, pr]):
                with patch("pr_labels.update") as write, self.assertRaisesRegex(RuntimeError, "Incomplete"):
                    sync(REPO, 7)
                write.assert_called_once_with(REPO, 7, {"docs", "skip:ci", "bug"}, {"docs"})

    def test_push_during_incomplete_list_cleanup_recomputes_docs_labels(self):
        old = details("old")
        new = details("new", {"bug"})
        replies = [old, "", old, new, DOC, new, new]
        with patch("pr_labels.api", side_effect=replies), patch("pr_labels.update") as write:
            sync(REPO, 7)
        self.assertEqual(
            write.call_args_list,
            [
                call(REPO, 7, {"bug", "skip:ci"}, set()),
                call(REPO, 7, {"bug"}, {"docs", "skip:ci"}),
            ],
        )

    def test_failed_file_read_restarts_with_the_latest_head(self):
        new = details("new", {"bug", "docs", "skip:ci"})
        replies = [details("old"), subprocess.CalledProcessError(1, "gh"), new, DOC, new]
        with (
            patch("pr_labels.api", side_effect=replies),
            patch("pr_labels.update") as write,
            patch("time.sleep") as sleep,
        ):
            sync(REPO, 7)
        sleep.assert_called_once_with(1)
        write.assert_not_called()

    def test_retry_after_partial_write_does_not_delete_twice(self):
        old, partial = details("head"), details("head", {"bug"})
        failure = subprocess.CalledProcessError(1, "gh")
        replies = [old, CODE, old, "", "frontend", failure, partial, CODE, partial, "frontend", "", partial]
        with patch("pr_labels.api", side_effect=replies) as api, patch("time.sleep") as sleep:
            sync(REPO, 7)
        sleep.assert_called_once_with(1)
        self.assertEqual(api.call_args_list.count(call(ENDPOINT + "/skip%3Aci", "--method", "DELETE")), 1)
        self.assertEqual(api.call_args_list.count(call(ENDPOINT, post={"labels": ["frontend"]})), 2)

    def test_persistent_file_errors_clear_only_skip_after_bounded_retries(self):
        pr = details("head", {"bug", "skip:ci", "docs"})
        replies = [pr, subprocess.CalledProcessError(1, "gh")] * 3 + [pr, pr]
        with (
            patch("pr_labels.api", side_effect=replies) as api,
            patch("pr_labels.update") as write,
            patch("time.sleep") as sleep,
            self.assertRaisesRegex(RuntimeError, "Incomplete"),
        ):
            sync(REPO, 7)
        self.assertEqual(sleep.call_args_list, [call(1), call(2)])
        self.assertEqual(api.call_count, len(replies))
        write.assert_called_once_with(REPO, 7, {"docs", "skip:ci", "bug"}, {"docs"})

    def test_persistent_metadata_failure_does_not_guess_labels(self):
        with (
            patch("pr_labels.api", side_effect=subprocess.CalledProcessError(1, "gh")) as api,
            patch("pr_labels.update") as write,
            patch("time.sleep") as sleep,
            self.assertRaises(subprocess.CalledProcessError),
        ):
            sync(REPO, 7)
        self.assertEqual(api.call_count, 3)
        self.assertEqual(sleep.call_args_list, [call(1), call(2)])
        write.assert_not_called()

    def test_late_run_reads_latest_revision_even_if_its_event_was_older(self):
        pr = details("new", {"bug", "frontend"})
        with patch("pr_labels.api", side_effect=[pr, CODE, pr]), patch("pr_labels.update") as write:
            sync(REPO, 7)
        write.assert_not_called()

    def test_label_workflow_is_independent_of_the_test_merge(self):
        workflow = (Path(__file__).parent / "workflows/labels.yml").read_text(encoding="utf-8")
        self.assertIn("pull_request_target:", workflow)
        self.assertIn("synchronize", workflow)
        self.assertIn("labels-${{ github.event.number }}", workflow)
        self.assertNotIn("workflow_run:", workflow)
        # Only the PR number and the label step token may be interpolated.
        self.assertEqual(
            re.findall(r"\$\{\{(.*?)\}\}", workflow, re.S), [" github.event.number ", " github.token "]
        )
        self.assertNotIn("uses:", workflow)
        self.assertNotIn("GITHUB_HEAD_REF", workflow)
        self.assertNotIn("GITHUB_EVENT_PATH", workflow)
        self.assertIn("pull-requests: write", workflow)
        fetch, writer = workflow.split("      - name: Update labels from GitHub file metadata")
        self.assertNotIn("TOKEN", fetch.upper())
        self.assertIn(
            'git fetch --depth=1 --no-tags "$GITHUB_SERVER_URL/$GITHUB_REPOSITORY.git" "$GITHUB_SHA"', fetch
        )
        self.assertIn(
            'git restore --source="$GITHUB_SHA" -- .github/pr_checks.py .github/pr_labels.py', fetch
        )
        self.assertIn("GH_TOKEN: ${{ github.token }}", writer)
        self.assertIn("run: python3 -B .github/pr_labels.py", writer)


if __name__ == "__main__":
    unittest.main()
