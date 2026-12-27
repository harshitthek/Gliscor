# Windows native UI trial

This branch compares a Gliscor Preview screen in GPUI, Slint and Iced. It leaves the shipping Tauri app and its lockfiles alone. None of the prototypes opens a device, reads settings or changes a system level.

Each adapter draws [the same scene](scene.rs) and uses the production recognizer's 31 levels per stroke. Labels and sliders are visual references. This trial excludes editing, the tray, accessibility, the original SVG path effects and a real touchpad.

| Scenario | Client | Update interval | Updates | Workload |
| --- | --- | ---: | ---: | --- |
| Preview | 920 × 630 | 16 ms | 186 | Two edge meters and an animated waveform |
| Meters | 920 × 630 | 48 ms | 62 | Sparse updates with a static center |
| Compact | 640 × 490 | 16 ms | 186 | Preview at minimum size |
| Large | 1000 × 680 | 16 ms | 186 | Preview scaled up for the virtual display |
| Settings | 920 × 630 | 16 ms | 186 | A text list with moving focus |
| Dense | 920 × 630 | 16 ms | 186 | Four animated bands |
| Rapid | 920 × 630 | 8 ms | 434 | Preview at twice the input rate |

The [workflow](../../.github/workflows/native-ui-trial.yml) runs on pushes that change the experiment on `perf/native-ui-trial`. Each build resolves its own dependencies and archives its Cargo.lock with the executable. Compare the four configurations on the same runner. GPUI uses its Windows backend. Slint uses Winit and software rendering. Iced runs twice from the same binary with `ICED_BACKEND` set to `wgpu` and `tiny-skia`. A virtual display can make GPU results unrepresentative of a laptop.

The observer starts a fresh process for each case and rotates the order over four rounds. Each configuration goes first once per case. The observer verifies the window size, background and both 50% meters before timing 1.8 seconds of idle CPU. A dedicated producer waits for the observer, then sends each event at an absolute deadline with at most one pending event. The UI never skips an input update. A renderer can still combine several updates into one display frame.

Before each capture, the observer centers the window in the Windows work area without resizing it. If only the client fits, it centers the client. A client larger than the work area fails the round. The log records the work area and any moves. Verified window time includes positioning and repainting.

The observer requires both meters to finish at 80%. It retries the visual checks for up to 3.5 seconds and saves client images for diagnosis. A bad frame, incorrect count or missing process fails the round. Only successful rounds go in `samples.csv`. Report the success count alongside medians. The first trial used different timers and a longer replay. Keep those results separate.

- Compare private working set in KiB before, during and after the replay. Samples cover the benchmark process and exclude shared pages and GPU device memory.
- Verified window time includes sampling overhead. Replay CPU is process time across all cores through the last update signal. Confirmed CPU also includes any pending draws through the final image check, which starts 150 ms after that signal.
- P50 and p95 describe callback intervals. P95 lateness measures delay from the common input schedule. Neither measures physical display latency.
