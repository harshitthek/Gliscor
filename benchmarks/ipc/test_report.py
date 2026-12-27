import unittest

from report import CASES, summarize


def run_log():
    yield {"event": "build"}
    yield {"event": "environment"}
    for name, size in CASES.items():
        for run, order in enumerate(("jupm", "jupm", "mpuj", "umjp", "pjmu"), start=-1):
            for letter in order:
                codec = dict(j="json", u="unchanged", m="msgpack", p="protobuf")[letter]
                block = dict(name=name, codec=codec, round=run)
                yield dict(block, event="start", host_cpu_ms=100, host_wall_ms=500)
                yield dict(block, event="stop", host_cpu_ms=150, host_wall_ms=2500, elapsed=1990)
                if run >= 0:
                    rows = []
                    for i in range(48):
                        skip = (
                            codec == "unchanged"
                            and i > 0
                            and (name == "idle" or (name == "levels" and i % size == 2))
                        )
                        rows.append(
                            dict(
                                index=i % size,
                                skipped=skip,
                                bytes=4 if skip else 600,
                                ready=48 - i,
                                bridge=48 - i,
                                decode=0,
                                encode=0.002,
                                render=0,
                            )
                        )
                    yield dict(block, event="samples", rows=rows)


class ReportTest(unittest.TestCase):
    def test_nearest_rank_tails_and_host_cpu_exclude_warmup(self):
        headers, *results = summarize(run_log())
        self.assertEqual(len(results), 96)
        idle = next(dict(zip(headers, r)) for r in results if r[:3] == ("idle", "unchanged", 0))
        self.assertEqual(idle["requests"], 48)
        self.assertEqual(idle["skipped"], 47)
        self.assertEqual(idle["bytes_per_poll"], 16.4)
        self.assertEqual(idle["p50_ready_ms"], 24)
        self.assertEqual(idle["p95_ready_ms"], 46)
        self.assertEqual(idle["host_core_pct"], 2.5)

    def test_incomplete_runs_and_extra_events_fail(self):
        events = list(run_log())
        for log in ([], events[:-1], events + [events[-1]]):
            with self.assertRaises(ValueError):
                summarize(log)
        events[-1]["rows"].pop()
        with self.assertRaisesRegex(ValueError, "Incomplete sample"):
            summarize(events)

    def test_cpu_uses_paired_native_timestamps_even_if_webview_duration_differs(self):
        events = list(run_log())
        for event in events:
            if event["event"] == "stop":
                event["elapsed"] = 1200
        headers, *rows = summarize(events)
        self.assertEqual({row[headers.index("host_core_pct")] for row in rows}, {2.5})

    def test_missing_or_invalid_native_boundaries_fail(self):
        for key, value in (
            ("host_wall_ms", None),
            ("host_wall_ms", 500),
            ("host_wall_ms", 499),
            ("host_cpu_ms", 99),
            ("host_cpu_ms", float("inf")),
        ):
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                events = list(run_log())
                stop = next(e for e in events if e["event"] == "stop" and e["round"] == 0)
                if value is None:
                    del stop[key]
                else:
                    stop[key] = value
                summarize(events)

    def test_invalid_timing_order_or_first_skip_fails(self):
        for change in (
            dict(ready=float("nan")),
            dict(encode=-1),
            dict(index=1),
            dict(skipped=True),
            dict(bytes=0),
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                log = list(run_log())
                next(b for b in log if b["event"] == "samples")["rows"][0].update(change)
                summarize(log)

    def test_every_idle_block_starts_fresh_then_skips_all_repeats(self):
        for index, change, reason in (
            (0, dict(skipped=True), "Invalid skip"),
            (1, dict(skipped=False), "one full idle"),
            (47, dict(skipped=False), "one full idle"),
            (47, dict(bytes=600), "JSON null"),
        ):
            with self.subTest(index=index, change=change), self.assertRaisesRegex(ValueError, reason):
                log = list(run_log())
                block = next(
                    b
                    for b in log
                    if b["event"] == "samples"
                    and b["name"] == "idle"
                    and b["codec"] == "unchanged"
                    and b["round"] == 3
                )
                block["rows"][index].update(change)
                summarize(log)
