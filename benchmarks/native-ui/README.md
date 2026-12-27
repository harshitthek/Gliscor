# Windows native UI trial

This branch compares a Gliscor Preview screen in GPUI, Slint and Iced. It leaves the shipping Tauri app and its lockfiles alone. None of the prototypes opens a device, reads settings or changes a system level.

All three draw the same 920 × 630 scene from [scene.rs](scene.rs). The meters use the production recognizer's 31 levels per stroke. A bar waveform models changing geometry. The labels and sliders are visual references. This trial excludes editing, the tray, accessibility, the original SVG path effects and a real touchpad.

| Adapter | Rendering path |
| --- | --- |
| GPUI | Positioned elements using the Windows backend |
| Slint | Winit with the software renderer and a model of rectangles and labels |
| Iced | Canvas with the default renderer selection |

The [workflow](../../.github/workflows/native-ui-trial.yml) runs only on pushes that change this experiment on `perf/native-ui-trial`. It pins the UI crate versions, resolves dependencies separately and saves each exact Cargo.lock next to its executable. Reuse those locks for a repeat run.

The observer rotates launch order on one Windows runner. Each trial waits seven seconds, replays 22 alternating strokes and stops scheduling ticks. The observer checks that both meters progress from 15 to 24 orange segments and saves the two client images. An invalid image, incomplete sequence or missing process fails the round. The result artifact retains completed rounds.

- Compare median private working set in KiB before, during and after the replay. Each sample covers the benchmark process. The measurements exclude shared pages and GPU device memory.
- Verified window time includes the observer's screenshot sampling interval. CPU time is process time across all cores. The idle rate covers the wait before the burst.
- P50 and p95 describe callback intervals in microseconds. The 16 ms timer is a request. The operating system, scheduling strategy and rendering load can affect actual cadence.
- Compare results from the same runner. A hosted VM may use a software graphics adapter. Check the images and repeat on real hardware before using these numbers to choose a UI.
