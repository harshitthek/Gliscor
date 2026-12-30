"""Check the standalone observer independently of Cargo and the desktop."""

import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import gesture_engine as engine

RESULT = {
    "reports": 1_320_000,
    "elapsed_ns": 150_000_000,
    "p50_batch_ns": 1_400_000,
    "p95_batch_ns": 1_900_000,
}


class GestureObserver(unittest.TestCase):
    def test_reads_only_exact_kib_fields_and_preserves_zero(self):
        self.assertEqual(engine.kib("Pss_Anon: 155 kB\nPss: 0 kB", "Pss"), 0)
        for invalid in ("", "SwapPss: 25 kB", "Pss: -1 kB", "Pss: 1 MB", "Pss: kB"):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                engine.kib(invalid, "Pss")

    def test_stat_ignores_parentheses_in_command_and_child_cpu(self):
        with tempfile.TemporaryDirectory() as folder:
            process = Path(folder)
            fields = "1 (engine ) child) S " + "0 " * 10 + "7 3 25 50\n"
            (process / "stat").write_text(fields)
            self.assertEqual(engine.cpu_ticks(process), 10)

    def test_target_uses_largest_pss_sample_including_contact(self):
        for usage, verdict in ((20480, "within"), (20481, "above")):
            samples = {"cold": (5, 40960), "contact": (usage, 40960), "after": (50, 40960)}
            text = engine.report(samples, 50000, (0, 14, 0), 100, RESULT)
            self.assertIn(f"{verdict} the 20 MiB target", text)
            self.assertIn("peak RSS of 50000 KiB (VmHWM)", text)

    def test_rejects_short_workloads_and_invalid_timings(self):
        for change in ({"reports": 0}, {"reports": 1_319_999}, {"p95_batch_ns": 10}, {"elapsed_ns": 0}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                engine.report({"cold": (1, 2)}, 3, (0, 0, 0), 100, RESULT | change)

    def test_measure_waits_for_each_stage_and_separates_idle_from_activity(self):
        replies = ["cold", "contact", "ready", json.dumps(RESULT)]
        writer = io.BytesIO()
        with (
            tempfile.TemporaryDirectory() as folder,
            patch.object(engine, "receive", side_effect=replies),
            patch.object(engine, "cpu_ticks", side_effect=[1, 1, 10, 35, 36, 37]),
            patch.object(engine.time, "sleep") as sleep,
        ):
            process = Path(folder)
            (process / "smaps_rollup").write_text("Pss: 80 kB\nRss: 90 kB\n")
            (process / "status").write_text("VmHWM: 110 kB\n")
            text = engine.measure(process, io.BytesIO(), writer, 100)
            self.assertEqual(sleep.call_count, 2)
        self.assertEqual(writer.getvalue(), b"\n\n\n")
        self.assertIn("0 (1 s cold), 25 (burst), 1 (1 s after)", text)
        self.assertIn("| after | 80 | 90 |", text)

    def test_unexpected_reply_cannot_start_a_burst(self):
        writer = io.BytesIO()
        with patch.object(engine, "receive", return_value="ready"), self.assertRaises(RuntimeError):
            engine.measure(Path("."), io.BytesIO(), writer, 100)
        self.assertEqual(writer.getvalue(), b"")
