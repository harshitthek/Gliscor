"""Regression tests for visible, path-specific pull request checks."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from pr_checks import ALL, SCANS, main, select_checks


class PullRequestChecks(unittest.TestCase):
    def test_empty_diff_and_images_do_not_request_runners(self):
        for paths in ([], ["docs/assets/screenshots/preview.png"]):
            self.assertEqual(select_checks(paths, has_nix=True), set())

    def test_docs_skip_build_but_packaged_help_requires_it(self):
        paths = ["README.md", "benchmarks/ipc/README.md", "docs/testing.md", "docs/linux.md"]
        self.assertEqual(select_checks(paths, has_nix=True), {"markdown", "spelling"})
        for path in ("docs/portable.md", "LICENSE", "THIRD-PARTY-NOTICES.txt"):
            self.assertIn("windows", select_checks([path], has_nix=False))

    def test_each_codeql_trigger_runs_all_four_scans_with_only_its_own_other_checks(self):
        self.assertEqual(SCANS, {"actions", "javascript", "python_scan", "rust_scan"})
        for path, other in {
            ".github/workflows/labels.yml": {"workflow_lint", "python", "spelling"},
            ".github/pr_labels.py": {"python", "spelling"},
            "tools/quality/example.js": {"frontend", "spelling"},
            "native/editor.rs": {"windows", "rustfmt", "spelling"},
        }.items():
            with self.subTest(path=path):
                self.assertEqual(select_checks([path], has_nix=True), other | SCANS)

    def test_lint_without_a_scan_does_not_start_codeql(self):
        paths = ["pyproject.toml", "rustfmt.toml", ".prettierrc.json", "docs/testing.md"]
        self.assertEqual(
            select_checks(paths, has_nix=True), {"python", "rustfmt", "frontend", "markdown", "spelling"}
        )

    def test_workflow_lint_uses_its_own_switch(self):
        workflow = (Path(__file__).parent / "workflows/pr.yml").read_text(encoding="utf-8")
        self.assertIn("if: fromJSON(needs.changes.outputs.checks).workflow_lint", workflow)
        self.assertNotIn("fromJSON(needs.changes.outputs.checks).actions", workflow)

    def test_mixed_changes_take_the_union_without_adding_workflow_lint(self):
        rust = {"windows", "macos", "linux", "nix_build", "rustfmt", "spelling"} | SCANS
        web = {"windows", "macos", "linux", "nix_build", "frontend", "spelling"} | SCANS
        python = {"windows", "python", "spelling"} | SCANS
        paths = ["src-tauri/src/main.rs", "frontend/main.tsx", "tests-web/desktop_ui.py"]
        for path, expected in zip(paths, [rust, web, python], strict=True):
            self.assertEqual(select_checks([path], has_nix=True), expected)
        self.assertEqual(select_checks(paths, has_nix=True), rust | web | python)

    def test_lockfiles_select_only_the_corresponding_audits(self):
        for path in ("package-lock.json", "tools/quality/package-lock.json", "src-tauri/Cargo.lock"):
            jobs = select_checks([path], has_nix=False)
            audit = "cargo_audit" if path.endswith("Cargo.lock") else "npm_audit"
            self.assertEqual(jobs & {"npm_audit", "cargo_audit"}, {audit})
            self.assertEqual("windows" in jobs, not path.startswith("tools/"))
            self.assertNotIn("spelling", jobs)

    def test_slint_builds_both_windows_packages_without_other_desktops(self):
        checks = {"windows", "spelling"}
        for path in ("native/ui/app.slint", ".github/package_windows.ps1"):
            self.assertEqual(select_checks([path], has_nix=True), checks)
        for path in (
            "native/editor.rs",
            "native/tests/level_reader.rs",
            "src-tauri/src/native.rs",
            "src-tauri/src/session.rs",
            "src-tauri/src/session/tests.rs",
            "src-tauri/tests/common/reader.rs",
            "src-tauri/tests/level_reader.rs",
        ):
            self.assertEqual(select_checks([path], has_nix=True), checks | {"rustfmt"} | SCANS)
        self.assertEqual(
            select_checks(["native/check_captures.py"], has_nix=True), checks | {"python"} | SCANS
        )

    def test_workflows_validate_the_jobs_they_define(self):
        for name, jobs in {
            "codeql": set(),
            "windows": {"windows", "ipc"},
            "engine": {"engine"},
            "slint-windows": {"windows"},
            "distribution": {"windows", "python"},
            "linux": {"linux", "nix_build"},
            "macos": {"macos"},
            "dependencies": {"npm_audit", "cargo_audit"},
            "quality": {"frontend", "python", "rustfmt", "markdown", "nix"},
        }.items():
            selected = select_checks([f".github/workflows/{name}.yml"], has_nix=True)
            self.assertEqual(selected, jobs | {"workflow_lint", "spelling"} | SCANS)

    def test_benchmark_runs_with_windows_and_never_for_app_only_changes(self):
        for path in ("native/main.rs", "windows.ps1", "report.py", "replay.ts"):
            selected = select_checks(["benchmarks/ipc/" + path], has_nix=False)
            self.assertTrue({"ipc", "windows"} <= selected)
        self.assertNotIn("ipc", select_checks(["frontend/main.tsx"], has_nix=True))

    def test_standalone_engine_does_not_schedule_desktop_builds(self):
        paths = ["crates/gliscor-core/examples/gesture_engine.rs", ".github/gesture_engine.py"]
        self.assertEqual(
            select_checks(paths, has_nix=True),
            {"engine", "rustfmt", "python", "spelling"} | SCANS,
        )
        for path in ("crates/gliscor-core/src/gesture/zones.rs", "crates/gliscor-core/src/replay.rs"):
            jobs = select_checks([path], has_nix=True)
            self.assertTrue({"engine", "linux", "macos", "windows", "nix_build"} <= jobs)
        for path in ("docs/testing.md", "frontend/main.tsx", "src-tauri/src/input.rs", "default.nix"):
            self.assertNotIn("engine", select_checks([path], has_nix=True))

    def test_cargo_changes_select_engine_for_shared_crate_only(self):
        for name in ("Cargo.toml", "Cargo.lock"):
            checks = {"windows", "rustfmt", "cargo_audit"} | SCANS
            if name == "Cargo.toml":
                checks.add("spelling")
            with self.subTest(name=name):
                self.assertEqual(select_checks([f"native/{name}"], has_nix=True), checks)
                desktop = checks | {"linux", "macos", "nix_build"}
                self.assertEqual(select_checks([f"src-tauri/{name}"], has_nix=True), desktop)
                self.assertEqual(
                    select_checks([f"crates/gliscor-core/{name}"], has_nix=True), desktop | {"engine"}
                )

    def test_new_core_modules_get_both_replay_and_desktop_checks(self):
        jobs = select_checks(["crates/gliscor-core/src/new.rs"], has_nix=True)
        self.assertEqual(
            jobs, {"windows", "linux", "macos", "nix_build", "engine", "rustfmt", "spelling"} | SCANS
        )

    def test_shared_inputs_rebuild_all_desktop_targets(self):
        for path in (
            "crates/gliscor-core/src/replay.rs",
            "src-tauri/build.rs",
            "src-tauri/Cargo.lock",
            "src-tauri/tauri.conf.json",
            "tests-web/swipes.json",
            "frontend/mark.svg",
            "package-lock.json",
            "tsconfig.json",
            "LICENSE",
            "THIRD-PARTY-NOTICES.txt",
        ):
            with self.subTest(path=path):
                self.assertTrue(
                    {"windows", "macos", "linux", "nix_build"} <= select_checks([path], has_nix=True)
                )

    def test_simulated_preview_and_mac_only_changes(self):
        desktop = {"windows", "linux", "nix_build", "macos"}
        jobs = select_checks(["src-tauri/src/simulated.rs"], has_nix=True)
        self.assertEqual(jobs & desktop, {"linux", "nix_build", "macos"})
        for path in ("src-tauri/tauri.macos.conf.json", "src-tauri/examples/macos_preview.rs"):
            self.assertEqual(select_checks([path], has_nix=False) & desktop, {"macos"})

    def test_platform_specific_changes_skip_unrelated_builds(self):
        for path in (
            "src-tauri/tauri.linux.conf.json",
            ".github/linux_preview.py",
            ".github/test_linux_preview.py",
        ):
            with self.subTest(path=path):
                jobs = select_checks([path], has_nix=True)
                self.assertTrue({"linux", "nix_build"} <= jobs)
                self.assertFalse({"windows", "macos"} & jobs)
        for path in (
            "benchmarks/ipc/native/main.rs",
            "src-tauri/src/input.rs",
            "src-tauri/src/output/audio.rs",
            "tests-web/desktop_ui.py",
            "docs/portable.md",
        ):
            with self.subTest(path=path):
                jobs = select_checks([path], has_nix=True)
                self.assertIn("windows", jobs)
                self.assertFalse({"linux", "nix_build", "macos"} & jobs)

    def test_cargo_audit_covers_all_manifests_and_lockfiles_without_nix(self):
        for folder in ("src-tauri", "native", "crates/gliscor-core"):
            for filename in ("Cargo.toml", "Cargo.lock"):
                path = f"{folder}/{filename}"
                with self.subTest(path=path):
                    jobs = select_checks([path], has_nix=False)
                    self.assertEqual(jobs & {"cargo_audit", "npm_audit", "nix_build"}, {"cargo_audit"})

    def test_router_changes_and_unknown_files_default_to_full_coverage(self):
        for path in (".github/pr_checks.py", ".github/workflows/pr.yml", "unknown/build.conf"):
            self.assertEqual(select_checks([path], has_nix=True), ALL)
            self.assertEqual(select_checks([path], has_nix=False), ALL - {"nix", "nix_build"})

    def test_nix_requires_a_remaining_source(self):
        self.assertEqual(select_checks(["default.nix"], has_nix=True), {"nix", "nix_build", "spelling"})
        self.assertEqual(select_checks(["default.nix"], has_nix=False), {"spelling"})

    def test_merge_diff_accounts_for_both_sides_of_renames_and_embedded_newlines(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "out"
            summary = Path(tmp) / "summary"
            with (
                patch.dict(os.environ, GITHUB_OUTPUT=str(out), GITHUB_STEP_SUMMARY=str(summary)),
                patch(
                    "subprocess.check_output", side_effect=[b"src-tauri/src/old.rs\0docs/a\nb.md\0", b""]
                ) as git,
            ):
                main()
            self.assertEqual(
                git.call_args_list[0].args[0],
                ["git", "diff", "--name-only", "-z", "--no-renames", "HEAD^1", "HEAD", "--"],
            )
            plan = json.loads(out.read_text().removeprefix("checks="))
            self.assertEqual(set(plan), ALL)
            enabled = {name for name, run in plan.items() if run}
            self.assertEqual(
                enabled, {"windows", "linux", "macos", "rustfmt", "markdown", "spelling"} | SCANS
            )
            self.assertIn("2 changed paths", summary.read_text())
            self.assertNotIn("old.rs", summary.read_text())

    def test_git_errors_fail_the_job_instead_of_skipping_checks(self):
        with patch("subprocess.check_output", side_effect=subprocess.CalledProcessError(1, "git")):
            with self.assertRaises(subprocess.CalledProcessError):
                main()
