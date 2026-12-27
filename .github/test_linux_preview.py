"""Linux process checks with a temporary /proc tree. No device access required."""

import subprocess
import tempfile
import unittest
from contextlib import chdir, redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import call, patch

from linux_preview import check_exit, check_native_close, check_preview, main, report_usage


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

    def test_partial_sample_is_identified_and_no_sample_fails(self):
        (self.proc / "12/smaps_rollup").write_text("")
        with redirect_stdout(StringIO()) as log:
            self.assertEqual(report_usage(10, "Start", self.proc), {11, 12})
            self.assertIn("sampled 1/2", log.getvalue())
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

    def test_replay_requires_a_driver_click_on_a_reachable_element(self):
        def respond(method, path, data):
            if path.endswith("/execute/sync"):
                script = data["script"]
                self.assertNotIn(".click()", script)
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
        self.enterContext(patch("linux_preview.descendants", return_value={12}))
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

    def test_a_forced_exit_does_not_count_as_normal_shutdown(self):
        self.set_up_window()
        self.app.wait.return_value = -9
        with self.assertRaisesRegex(RuntimeError, "status -9"):
            check_native_close(Path("/bin/gliscor"))

    def test_an_unresponsive_app_fails_before_cleanup(self):
        self.set_up_window()
        self.app.wait.side_effect = subprocess.TimeoutExpired("gliscor", 10)
        with self.assertRaises(subprocess.TimeoutExpired):
            check_native_close(Path("/bin/gliscor"))
        self.app.kill.assert_called_once_with()
        self.check_helpers.assert_not_called()
