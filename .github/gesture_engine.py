"""Sample only the standalone Rust process at explicit replay checkpoints on Linux."""

import json
import os
import select
import subprocess
import sys
import time
from pathlib import Path
from typing import IO

TARGET_KIB = 20 * 1024


def kib(text: str, key: str) -> int:
    for line in text.splitlines():
        if line.startswith(key + ":"):
            _, value, unit = line.split()
            if unit == "kB" and value.isdecimal():
                return int(value)
    raise ValueError(f"Missing or invalid {key} in procfs")


def memory(process: Path) -> tuple[int, int]:
    rollup = (process / "smaps_rollup").read_text()
    return kib(rollup, "Pss"), kib(rollup, "Rss")


def cpu_ticks(process: Path) -> int:
    # Fields 14 and 15 follow the parenthesized command, which can contain spaces or ')'.
    fields = (process / "stat").read_text().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def idle_ticks(process: Path) -> int:
    start = cpu_ticks(process)
    time.sleep(1)
    return cpu_ticks(process) - start


def receive(stream: IO[bytes]) -> str:
    line = b""
    deadline = time.monotonic() + 30
    while not line.endswith(b"\n"):
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([stream], [], [], remaining)[0]:
            raise TimeoutError("No checkpoint from gesture engine")
        chunk = os.read(stream.fileno(), 4096)
        if not chunk or len(line) + len(chunk) > 4096:
            raise RuntimeError("Invalid gesture engine checkpoint")
        line += chunk
    return line.decode().strip()


def measure(process: Path, reader: IO[bytes], writer: IO[bytes], hz: int) -> str:
    samples: dict[str, tuple[int, int]] = {}

    def sample(stage: str) -> None:
        if receive(reader) != stage:
            raise RuntimeError(f"Expected {stage} checkpoint")
        samples[stage] = memory(process)

    def advance() -> None:
        writer.write(b"\n")
        writer.flush()

    sample("cold")
    cold = idle_ticks(process)
    advance()
    sample("contact")
    advance()
    sample("ready")
    start = cpu_ticks(process)
    advance()
    result = json.loads(receive(reader))
    active = cpu_ticks(process) - start
    warm = idle_ticks(process)
    samples["after"] = memory(process)
    peak = kib((process / "status").read_text(), "VmHWM")
    return report(samples, peak, (cold, active, warm), hz, result)


def report(
    samples: dict[str, tuple[int, int]],
    peak: int,
    ticks: tuple[int, int, int],
    hz: int,
    result: dict[str, int],
) -> str:
    count = result["reports"]
    elapsed = result["elapsed_ns"]
    median, tail = result["p50_batch_ns"], result["p95_batch_ns"]
    if count != 1_320_000 or not 0 < median <= tail <= elapsed:
        raise ValueError("Incomplete timed workload")
    highest = max(pss for pss, _ in samples.values())
    verdict = "within" if highest <= TARGET_KIB else "above"
    cold, active, warm = ticks
    rows = [f"| {stage} | {pss} | {rss} |" for stage, (pss, rss) in samples.items()]
    return "\n".join(
        [
            "### Standalone Rust gesture engine",
            "",
            "| Checkpoint | PSS (KiB) | RSS (KiB) |",
            "| --- | ---: | ---: |",
            *rows,
            "",
            f"- Highest sampled PSS was {highest / 1024:.3f} MiB, {verdict} the 20 MiB target.",
            f"- Linux estimated a peak RSS of {peak} KiB (VmHWM).",
            f"- CPU ticks at {hz} Hz were {cold} (1 s cold), {active} (burst), {warm} (1 s after).",
            f"- {count:,} reports took {elapsed / 1e6:.2f} ms, averaging {elapsed / count:.1f} ns/report.",
            f"- Per 100 cycles, p50 was {median / 1e6:.3f} ms and p95 was {tail / 1e6:.3f} ms.",
        ]
    )


def run(binary: Path) -> str:
    if sys.platform != "linux":
        raise RuntimeError("Linux procfs is required")
    hz = os.sysconf("SC_CLK_TCK")
    with subprocess.Popen([binary.resolve()], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
        assert child.stdin and child.stdout
        try:
            summary = measure(Path("/proc") / str(child.pid), child.stdout, child.stdin, hz)
            child.stdin.write(b"\n")
            child.stdin.close()
            if child.wait(timeout=5):
                raise RuntimeError("Gesture engine failed")
            return summary
        finally:
            if child.poll() is None:
                child.kill()


if __name__ == "__main__":
    print(run(Path(sys.argv[1])))
