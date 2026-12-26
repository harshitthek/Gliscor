"""Check a complete native run and report each round separately."""

import csv
import itertools
import json
import math
import sqlite3
import sys
from collections.abc import Iterable
from pathlib import Path
from typing import Any

CASES = {"idle": 1, "swipe": 16, "cancel": 5, "calibration": 9, "shortcut": 4, "levels": 3}
CODECS = ("json", "unchanged", "msgpack", "protobuf")


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def number(x):
    require(type(x) in (int, float) and math.isfinite(x) and x >= 0, "Invalid timing")
    return x


def delta(start, stop, key):
    require(key in start and key in stop, f"Missing {key}. Repeat the run with the current benchmark.")
    return number(number(stop[key]) - number(start[key]))


def samples(records: Iterable[dict[str, Any]]):
    events = iter(records)
    require(next(events, {}).get("event") == "build", "Missing build metadata")
    require(next(events, {}).get("event") == "environment", "Missing WebView metadata")
    for name, size in CASES.items():
        for run in range(-1, 4):
            offset = max(run, 0) // 2
            order = tuple(CODECS[(offset + i) % len(CODECS)] for i in (0, 1, 3, 2))
            if run in (1, 3):
                order = order[::-1]
            for codec in order:

                def read(event):
                    row = next(events, {})
                    require(
                        (row.get("event"), row.get("name"), row.get("round"), row.get("codec"))
                        == (event, name, run, codec),
                        f"Expected {event} for {name}/{run}/{codec}",
                    )
                    return row

                start = read("start")
                stop = read("stop")
                if run < 0:
                    continue
                cpu = delta(start, stop, "host_cpu_ms")
                elapsed = delta(start, stop, "host_wall_ms")
                rows = read("samples")["rows"]
                require(
                    elapsed > 0 and number(stop["elapsed"]) > 0 and len(rows) == 48, "Incomplete sample block"
                )
                for i, row in enumerate(rows):
                    require(row["index"] == i % size, "Wrong snapshot order")
                    require(type(row["skipped"]) is bool, "Missing skip marker")
                    require(not row["skipped"] or (codec == "unchanged" and i > 0), "Invalid skip")
                    if name == "idle" and codec == "unchanged":
                        require(row["skipped"] == (i > 0), "Expected one full idle snapshot")
                    require(type(row["bytes"]) is int and row["bytes"] > 0, "Missing payload")
                    if row["skipped"]:
                        require(row["bytes"] == 4, "Skipped response must be JSON null")
                    times = [number(row[k]) for k in ("ready", "encode", "bridge", "decode", "render")]
                    yield name, codec, run, i, row["bytes"], row["skipped"], *times, cpu, elapsed
    require(next(events, None) is None, "Unexpected trailing data")


def summarize(events):
    db = sqlite3.connect(":memory:")
    try:
        db.execute("""CREATE TABLE samples(name, codec, round, request, bytes, skipped,
                    ready, encode, bridge, unpack, render, cpu, elapsed)""")
        db.executemany("INSERT INTO samples VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)", samples(events))
        cursor = db.execute(Path(__file__).with_suffix(".sql").read_text(encoding="utf8"))
        headers = [column[0] for column in cursor.description]
        return list(itertools.chain([headers], cursor))
    finally:
        db.close()


if __name__ == "__main__":
    path = Path(sys.argv[1])
    with path.open(encoding="utf8") as source:
        results = summarize(map(json.loads, source))
    with path.with_suffix(".csv").open("w", newline="", encoding="utf8") as target:
        csv.writer(target).writerows(results)
    print(f"Verified {len(results) - 1} blocks. Per-round results in {path.with_suffix('.csv')}")
