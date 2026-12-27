# Does binary IPC make the desktop preview faster?

Gliscor reads a snapshot from Rust after each 40 ms pause while the window is visible.
An idle window often receives the same settings, levels and coordinates again.
This benchmark compares changing the encoding with a simpler change, skipping identical updates.

The [Windows benchmark](https://github.com/harshitthek/Gliscor/actions/runs/51833229493)
skipped 188 of 192 idle renders. All four variants had a median of 2.3 ms from
request to usable snapshot during swipes. The [desktop](../../docs/architecture.md#desktop-updates)
uses JSON and checks the window's last displayed revision before skipping a repeat.
The benchmark replays requests in order without that extra revision check.
Settings, backups and recovery still use the same JSON format.

## Run on Windows

The [Windows workflow](../../.github/workflows/windows.yml) runs the experiment on pull
requests that change benchmark code, fixtures or the Windows workflow.
Editing this README alone skips the experiment. For a manual run, select **Replay synthetic
snapshots in an isolated WebView2 window**. Download the **Gliscor-IPC** artifact.
It contains the raw JSON Lines log and a CSV with one row per measured block.
Hosted runners check the protocol and give a first timing sample. Repeat on a
laptop with a fixed power plan before making a performance decision.

For a local run, use PowerShell 7, Python 3.11+ and the
[Windows development setup](../../docs/development.md#windows-desktop).
Build the usual release first. The benchmark builds a second Cargo target under
`build/ipc-<id>/`. Allow space for a clean build and keep the test window visible.

```powershell
./benchmarks/ipc/windows.ps1
```

The script copies the backend into a fresh directory, replaces the entry point
there and launches only that copy. It enables the `webview` feature and leaves
sign-in and single-instance handling to the regular `desktop` build.
The benchmark has its own application ID.
It starts no input listeners or output workers, reads no saved preferences and
sends no shortcuts. Use `-PrepareOnly` to check the TypeScript and build the
isolated frontend without running Cargo or opening a window.

## What crosses the bridge

| Variant | Response | Work on each request |
| --- | --- | --- |
| JSON | A normal Tauri JSON result | Clone and serialize the snapshot. |
| Skip repeats | JSON snapshot or `null` | Compare the serialized snapshot with the previous one. Reuse the previous view on a match. |
| MessagePack | Raw bytes | Encode a [MessagePack map](https://github.com/msgpack/msgpack/blob/master/spec.md) with the same field names. |
| Protobuf | Raw bytes | Encode a [Protobuf Struct](https://protobuf.dev/reference/protobuf/google.protobuf/#struct) with dynamic values and lists. |

The binary paths include the cost of converting the Rust snapshot to a dynamic
value. The small writers and readers handle only these fixtures. They use
[Tauri's raw responses](https://v2.tauri.app/develop/calling-rust/#returning-array-buffers)
and have no role in decoding user files. Protobuf Struct still carries field
names. This experiment makes no prediction about generated, typed messages.

The [Rust fixtures](native/fixtures.rs) cover visible idle, a side swipe, cancellation
with five fingers, three calibration strokes, a saved shortcut and missing levels
followed by zero and mute. The same frames go through all four variants. The first
poll must always send the whole snapshot. After each block the driver checks decoded
values, key presence, order and skip decisions against the original JSON snapshots.
A hidden window aborts a measurement. A [separate Edge test](../../tests-web/desktop_ui.py)
checks that the actual app stops polling while hidden and resumes when visible.

Each case gets a warm-up pass per variant and four rounds of 48 polls per variant.
Each variant runs first, second, third and fourth once. Every ordered pair occurs
once within rounds. The driver waits 40 ms after each render before the next
request. It counts 4,608 measured polls in 96 blocks.

## Read the results

PowerShell records the commit, machine model, Windows version, power plan,
executable sizes and time to build the isolated backend. The benchmark also
records the [WebView2 version](https://docs.rs/tauri/latest/tauri/fn.webview_version.html).
The benchmark executable replaces the production entry point and includes every
codec. Its size and build time cannot establish the cost of shipping one codec.

| CSV column | Interpretation |
| --- | --- |
| `p50_ready_ms`, `p95_ready_ms` | Nearest-rank request-to-usable-snapshot latency before React work. |
| `mean_invoke_ms` | Elapsed time inside Tauri invocation, including native work and automatic JSON decoding. |
| `mean_encode_ms` | Rust clone, comparison where applicable and serialization, already inside invocation time. |
| `mean_extra_decode_ms` | JavaScript unpacking and selection of the current frame after invocation. |
| `mean_render_ms` | Synchronous React update of the touch surface and both channels. Screen paint is excluded. |
| `host_core_pct` | Rust host CPU time divided by wall time between the same two native measurements, as a percentage of one core. WebView2 child processes are excluded. |
| `bytes_per_poll`, `skipped` | Mean response body size before transport framing and number of skipped renders. A skipped poll still sends four bytes. |

At the start and end of each block, Rust reads a monotonic clock and the
[process kernel and user times](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes)
before writing the event. PowerShell only collects the log. The WebView's
`elapsed` field measures its own replay duration. Older logs without paired
native timestamps need a new run to report CPU usage.

[Perfetto](https://perfetto.dev/docs/analysis/perfetto-sql-getting-started) uses SQL to
analyze performance traces. Here Python validates the sequence and loads the
samples into an in-memory SQLite database. The [SQL report](report.sql) uses
[window functions](https://www.sqlite.org/windowfunctions.html) to rank samples
separately for each round. No database or extra runtime ships with Gliscor.
To regenerate the CSV, pass the log path to `python -B benchmarks/ipc/report.py`.

## Local decode check

Run the tests with Node 24 and Python. The optional last command uses existing
Python `msgpack` and `google.protobuf` packages as independent encoders.

```powershell
node --test benchmarks/ipc/replay.test.mjs
python -B -m unittest discover -s benchmarks/ipc
node benchmarks/ipc/local.mjs
```

One Windows run with Node 24.12.0, MessagePack 1.1.2 and Protobuf 7.36.0 used
synthetic frontend snapshots based on `8bae2e5`. Each batch held 48 pre-encoded
polls. After eight warm-ups, the table reports the median and p95 of 40 batch
averages in microseconds per poll. JSON starts as text and the binary readers
start with an ArrayBuffer. This excludes Rust, IPC and rendering.

| Variant | Idle bytes/poll | Idle p50 / p95 µs | Swipe bytes/poll | Swipe p50 / p95 µs |
| --- | ---: | ---: | ---: | ---: |
| JSON | 551.0 | 2.90 / 3.45 | 580.7 | 3.38 / 5.50 |
| Skip repeats | 15.4 | 0.19 / 0.39 | 580.7 | 3.35 / 4.04 |
| MessagePack | 369.0 | 15.74 / 19.54 | 398.1 | 18.32 / 21.57 |
| Protobuf Struct | 635.0 | 27.52 / 33.09 | 688.4 | 30.24 / 32.81 |

Skip repeats saved 47 renders per idle block in the replay and none on the moving
swipe. MessagePack saved bytes on both inputs but took longer to unpack here.
Before adding a schema or code generator, require repeatable improvements in
Windows p95 or CPU over the better JSON variant, larger than round-to-round
variation, with identical output. Check clean build time and executable size
on the proposed production change before adopting it.
