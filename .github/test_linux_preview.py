"""Linux process checks with a temporary /proc tree. No device access required."""

import json
import subprocess
import tempfile
import unittest
from contextlib import chdir, redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import call, patch

from linux_preview import (
    check_exit,
    check_native_close,
    check_preview,
    compare_packages,
    main,
    report_usage,
    set_viewport,
)


class LinuxPackages(unittest.TestCase):
    deb = b"__TAURI_BUNDLE_TYPE_VAR_DEB"
    rpm = b"__TAURI_BUNDLE_TYPE_VAR_RPM"

    def test_only_the_patched_token_may_differ_even_with_embedded_constants(self):
        prefix = b"\x7fELF\0" + self.deb + self.rpm
        compare_packages(prefix + self.deb + b"\0code", prefix + self.rpm + b"\0code")

    def test_rejects_wrong_markers_truncation_and_other_binary_changes(self):
        for deb, rpm in [
            (b"", b""),
            (self.deb, self.deb),
            (self.rpm, self.deb),
            (self.deb, b"\0" + self.rpm),
            (self.deb + self.deb, self.rpm + self.rpm),
            (b"a" + self.deb, b"b" + self.rpm),
            (self.deb + b"\x00", self.rpm + b"\x01"),
            (self.deb + b"x", self.rpm),
        ]:
            with self.subTest(deb=deb, rpm=rpm), self.assertRaises(ValueError):
                compare_packages(deb, rpm)


class LinuxPreview(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.proc = Path(directory.name)
        self.process(10, "11", 8192)  # WebDriver, excluded
        self.process(11, "12", 2048)
        self.process(12, "", 1024)

    def process(self, pid: int, children: str, pss: int):
        folder = self.proc / str(pid)
        (folder / "fd").mkdir(parents=True)
        thread = folder / "task" / str(pid)
        thread.mkdir(parents=True)
        (thread / "children").write_text(children)
        (folder / "smaps_rollup").write_text(f"Rss: 99999 kB\nPss: {pss} kB\nPss_Anon: 12 kB\n")

    def test_sums_pss_once_per_helper_without_driver_or_rss(self):
        thread = self.proc / "11/task/13"
        thread.mkdir()
        (thread / "children").write_text("12")
        with redirect_stdout(StringIO()) as log:
            observed = report_usage(10, "After 50 swipes", self.proc)
        self.assertEqual(observed, {11, 12})
        self.assertIn("After 50 swipes PSS 3.0 MiB, sampled 2/2", log.getvalue())

    def test_profile_keeps_process_breakdowns_separate_and_drops_raw_names(self):
        # Reproduce the kernel's 15-byte comm limit for these ASCII process names.
        names = ["gliscor", "WebKitWebProcess", "WebKitNetworkProcess", "WebKitGPUProcess", "private-label"]
        for pid, name in enumerate(names, start=11):
            if pid > 12:
                self.process(pid, "", 0)
            (self.proc / f"{pid}/comm").write_text(name[:15] + "\n")
        (self.proc / "12/smaps_rollup").write_text(
            "Pss: 1024 kB\nPss_Anon: 900 kB\nPss_File: 124 kB\nPss_Shmem: 0 kB\n"
        )
        (self.proc / "11/task/11/children").write_text("12 13 14 15")
        with redirect_stdout(StringIO()) as log:
            report_usage(10, "Replay 3", self.proc)
        text = log.getvalue()
        self.assertIn("Replay 3 PSS 3.0 MiB, sampled 5/5", text)
        self.assertNotIn("private-label", text)
        profile = json.loads(text.split("GLISCOR_MEMORY ")[1])
        self.assertEqual((profile["phase"], profile["expected"]), ("Replay 3", 5))
        samples = profile["samples_kib"]
        self.assertEqual([s["role"] for s in samples], ["app", "web", "network", "gpu", "other"])
        self.assertNotIn("Pss_File", samples[0])
        self.assertEqual(
            samples[1], {"role": "web", "Pss": 1024, "Pss_Anon": 900, "Pss_File": 124, "Pss_Shmem": 0}
        )

    def test_partial_sample_is_identified_and_no_sample_fails(self):
        (self.proc / "12/smaps_rollup").write_text("")
        with redirect_stdout(StringIO()) as log:
            self.assertEqual(report_usage(10, "Start", self.proc), {11, 12})
            self.assertIn("sampled 1/2", log.getvalue())
            profile = json.loads(log.getvalue().split("GLISCOR_MEMORY ")[1])
            self.assertEqual(profile["expected"], 2)
            self.assertEqual(len(profile["samples_kib"]), 1)
            self.assertEqual(profile["samples_kib"][0]["role"], "unknown")
            (self.proc / "10/task/10/children").write_text("")
            with self.assertRaisesRegex(RuntimeError, "No process memory sample"):
                report_usage(10, "Start", self.proc)

    def test_open_input_device_in_a_helper_fails(self):
        (self.proc / "12/fd/6").touch()
        with patch.object(Path, "readlink", return_value="/dev/input/event6"):
            with self.assertRaisesRegex(RuntimeError, "Unexpected input device"):
                report_usage(10, "Start", self.proc)

    def test_orphaned_helper_still_fails_after_driver_loses_it(self):
        (self.proc / "10/task/10/children").write_text("")
        with patch("linux_preview.time.sleep"):
            with self.assertRaisesRegex(RuntimeError, r"\[12\]"):
                check_exit(10, {12}, self.proc)
        check_exit(10, {99}, self.proc)


class LinuxWindow(unittest.TestCase):
    def test_memory_checkpoints_cover_resize_recovery_and_optional_warm_swipes(self):
        for repeat in (False, True):
            checkpoints = []
            swipes = 0

            def press(session, selector):
                nonlocal swipes
                if selector == "header .key":
                    swipes += 1

            def respond(method, path, data):
                if ".channel output" in data["script"]:
                    left = 50 if not swipes else 80 if swipes % 2 else 20
                    return [f"{left}%", "50%"]
                return True

            def sample(parent, label):
                checkpoints.append((swipes, label))
                return {len(checkpoints)}

            with (
                self.subTest(repeat=repeat),
                patch("linux_preview.driver", side_effect=respond),
                patch("linux_preview.click", side_effect=press),
                patch("linux_preview.set_viewport") as resize,
                patch("linux_preview.report_usage", side_effect=sample),
                patch("linux_preview.time.sleep") as sleep,
                redirect_stdout(StringIO()),
            ):
                observed = check_preview("/session/1", 10, repeat=repeat)
                expected = [(0, "Fresh launch"), *((n, f"Replay {n}") for n in [1, 2, 3, 10, 25])]
                expected.append((50, "After 50 swipes"))
                if repeat:
                    expected.extend([(75, "Replay 75"), (100, "After 100 swipes")])
                expected.append((100 if repeat else 50, "Idle 12s"))
                self.assertEqual(checkpoints, expected)
                self.assertEqual(observed, set(range(1, len(expected) + 1)))
                self.assertEqual(resize.call_count, 3)
                self.assertEqual(sleep.call_args_list, [call(2)] * (3 if repeat else 2) + [call(10)])

    def test_corrects_outer_window_size_but_requires_exact_webview_dimensions(self):
        requests = []

        def respond(method, path, data):
            if path.endswith("/window/rect"):
                requests.append(data)
                return data
            self.assertEqual(data["script"], "return [innerWidth, innerHeight]")
            return [requests[-1]["width"] - 2, requests[-1]["height"] - 28]

        with patch("linux_preview.driver", side_effect=respond), patch("linux_preview.time.sleep"):
            set_viewport("/session/1", 640, 490)
        self.assertEqual(requests, [{"width": 640, "height": 490}, {"width": 642, "height": 518}])

    def test_zero_or_clamped_viewport_never_passes(self):
        for size in ([0, 0], [920, 629]):
            with (
                self.subTest(size=size),
                patch("linux_preview.driver", return_value=size),
                patch("linux_preview.time.sleep"),
                self.assertRaisesRegex(TimeoutError, "Expected WebKit viewport"),
            ):
                set_viewport("/session/1", 920, 630)

    def test_both_launches_use_the_same_local_binary_even_with_a_bare_name(self):
        with (
            tempfile.TemporaryDirectory() as directory,
            chdir(directory),
            patch("linux_preview.subprocess.Popen") as spawn,
            patch("linux_preview.subprocess.run") as wm,
            patch(
                "linux_preview.driver", side_effect=[{"ready": True}, {"sessionId": "test"}, None]
            ) as driver,
            patch("linux_preview.check_preview", return_value=set()),
            patch("linux_preview.check_exit"),
            patch("linux_preview.check_native_close") as standalone,
        ):
            binary = Path("./gliscor")
            binary.touch()
            expected = binary.resolve(strict=True)
            spawn.return_value.poll.return_value = None
            spawn.return_value.__enter__.return_value.poll.return_value = None
            wm.return_value.returncode = 0
            main(binary)
            options = driver.call_args_list[1].args[2]["capabilities"]["alwaysMatch"]
            self.assertEqual(options["webkitgtk:browserOptions"]["binary"], str(expected))
            standalone.assert_called_once_with(expected)

    def test_viewport_diagnostics_cannot_count_as_a_successful_hit_test(self):
        with (
            patch("linux_preview.driver", side_effect=[True, ["50%", "50%"], {"scrollWidth": 921}]),
            patch("linux_preview.set_viewport"),
            patch("linux_preview.report_usage", return_value={11}),
            patch("linux_preview.time.sleep"),
            self.assertRaisesRegex(RuntimeError, "scrollWidth.*921"),
        ):
            check_preview("/session/1", 10)

    def test_replay_requires_a_driver_click_on_a_reachable_element(self):
        def respond(method, path, data):
            if path.endswith("/execute/sync"):
                script = data["script"]
                self.assertNotIn(".click()", script)
                if "return [innerWidth, innerHeight]" in script:
                    return [920, 630]
                if ".channel output" in script:
                    return ["50%", "50%"]
                return True
            if path.endswith("/window/rect"):
                return None
            if path.endswith("/element"):
                self.assertEqual(data, {"using": "css selector", "value": "header .key"})
                return {"element-6066-11e4-a52e-4f735466cecf": "replay-id"}
            self.assertEqual((method, path), ("POST", "/session/1/element/replay-id/click"))
            raise RuntimeError("element click intercepted")

        with (
            patch("linux_preview.driver", side_effect=respond),
            patch("linux_preview.report_usage", return_value={11}),
            patch("linux_preview.time.sleep"),
            self.assertRaisesRegex(RuntimeError, "element click intercepted"),
        ):
            check_preview("/session/1", 10)

    def set_up_window(self):
        self.enterContext(patch("linux_preview.sys.platform", "linux"))
        process = self.enterContext(patch("linux_preview.subprocess.Popen"))
        self.app = process.return_value.__enter__.return_value
        self.app.pid = 11
        self.app.poll.side_effect = lambda: self.app.returncode
        self.app.returncode = None
        self.run_command = self.enterContext(patch("linux_preview.subprocess.run"))
        self.run_command.return_value.returncode = 0
        self.run_command.return_value.stdout = (
            "0x01 0 33 host Gliscor\n0x02 0 11 host Unrelated\n0x03 0 11 host Gliscor\n"
        )
        self.children = self.enterContext(patch("linux_preview.descendants", return_value={12}))
        self.pidfd = self.enterContext(patch("linux_preview.os.pidfd_open", create=True, return_value=112))
        self.close_fd = self.enterContext(patch("linux_preview.os.close"))
        self.send = self.enterContext(patch("linux_preview.signal.pidfd_send_signal", create=True))
        self.enterContext(patch("linux_preview.signal.SIGKILL", 9, create=True))
        self.check_helpers = self.enterContext(patch("linux_preview.check_exit"))

    def test_close_targets_the_launched_window_and_waits_for_a_clean_exit(self):
        self.set_up_window()

        def exited(timeout):
            self.assertEqual(
                self.run_command.call_args, call(["wmctrl", "-i", "-c", "0x03"], check=True, timeout=5)
            )
            self.assertFalse(self.check_helpers.called)
            self.app.returncode = 0
            return 0

        self.app.wait.side_effect = exited
        check_native_close(Path("/bin/gliscor"))
        self.app.wait.assert_called_once_with(timeout=10)
        self.app.kill.assert_not_called()
        self.check_helpers.assert_called_once_with(11, {12})
        self.send.assert_not_called()
        self.close_fd.assert_called_once_with(112)

    def test_a_forced_exit_does_not_count_as_normal_shutdown(self):
        self.set_up_window()
        self.app.wait.return_value = -9
        with self.assertRaisesRegex(RuntimeError, "status -9"):
            check_native_close(Path("/bin/gliscor"))

    def test_an_unresponsive_app_fails_before_cleanup(self):
        self.set_up_window()
        self.children.side_effect = [{12}, {12, 13}]
        self.pidfd.side_effect = [112, 113]
        self.send.side_effect = [ProcessLookupError(), None]
        self.app.wait.side_effect = subprocess.TimeoutExpired("gliscor", 10)
        with self.assertRaises(subprocess.TimeoutExpired):
            check_native_close(Path("/bin/gliscor"))
        self.app.kill.assert_called_once_with()
        self.assertEqual(self.pidfd.call_args_list, [call(12), call(13)])
        self.assertEqual(self.send.call_args_list, [call(112, 9), call(113, 9)])
        self.assertEqual(self.close_fd.call_args_list, [call(113), call(112)])
        self.check_helpers.assert_not_called()

    def test_reparented_helper_is_cleaned_up_without_hiding_failure(self):
        self.set_up_window()
        self.app.returncode = 0
        self.app.poll.side_effect = [None, 0]
        self.app.wait.return_value = 0
        self.check_helpers.side_effect = RuntimeError("Processes still present")
        with self.assertRaisesRegex(RuntimeError, "Processes still present"):
            check_native_close(Path("/bin/gliscor"))
        self.send.assert_called_once_with(112, 9)
        self.close_fd.assert_called_once_with(112)
        self.app.kill.assert_not_called()
