# Development setup

Windows uses Slint by default. The Tauri fallback, Linux and macOS previews use React and TypeScript. Rust owns the Windows touchpad reader and device controls. You can work on layout, the browser demo and shared gesture fixtures without installing Rust.

## Browser demo and Tauri frontend

Use Node.js 24 and npm. In PowerShell, start in the folder where you want to keep Gliscor. If you already have a checkout, open it and skip the first two commands.

```powershell
git clone https://github.com/harshitthek/Gliscor.git
Set-Location Gliscor
npm ci --ignore-scripts
npm run dev
```

Open [the local demo](http://127.0.0.1:1420) and drag up or down inside either strip. The demo uses a mouse and simulated levels. It has no connection to Windows controls. Stop the dev server before launching Tauri, which starts its own server on the same port.

```powershell
npm test
npm run build
```

The production frontend goes into `dist/`. [The testing guide](testing.md) covers the desktop UI simulation in Edge.

## Windows desktop

Use Windows 11 x64, stable Rust targeting MSVC, Microsoft C++ build tools and a Windows SDK. Run `npm ci --ignore-scripts` first. The Slint build uses the Tauri CLI to generate the icon at build time.

```powershell
npm run tauri -- icon frontend/mark.svg
cargo build --manifest-path native/Cargo.toml --release --locked
```

The Slint executable is `native\target\release\gliscor-slint.exe`. See [native checks](../native/README.md) for the screenshot tests.

The Tauri fallback requires [WebView2 and the Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/). Run `npm run tauri -- dev` to open it in development mode.

Quit any other copy before launching. Gliscor uses a single application instance. The development executable shares the same application identifier and preferences as the portable build. Back up settings before changing configuration code. Use Preview or an isolated test account for development.

For the Tauri fallback executable without an installer, run the following after generating the icon.

```powershell
npm run tauri -- build --no-bundle -- --locked
```

The executable is `src-tauri\target\release\gliscor.exe`. The [Windows workflow](../.github/workflows/windows.yml) provides an alternative if local toolchain space is limited.

## Gesture development on other platforms

With Rust installed, run `cargo test --manifest-path crates/gliscor-core/Cargo.toml --locked --lib`
from the repository root. On Windows, Linux and macOS this tests the recognizer,
calibration and simulated replay without Tauri, generated icons or access to
input devices. For a native window, see [Linux Preview](linux.md) or [macOS Preview](macos.md).

The [core manifest](../crates/gliscor-core/Cargo.toml) has its own lockfile.
When changing core dependencies, check the locks in `crates/gliscor-core/`,
`native/` and `src-tauri/`. Each desktop resolves its own dependency tree.

### Measure the standalone gesture engine

On Linux, run these commands from the repository root with stable Rust, Python 3.11 or later and access to `/proc`.

```sh
cargo build --manifest-path crates/gliscor-core/Cargo.toml --release --locked --example gesture_engine
python3 -B .github/gesture_engine.py crates/gliscor-core/target/release/examples/gesture_engine
```

The [observer](../.github/gesture_engine.py) starts one [Rust process](../crates/gliscor-core/examples/gesture_engine.rs) and samples it at four checkpoints. The engine waits on a pipe between stages. It never opens a touchpad or window.

| Checkpoint | Engine state |
| --- | --- |
| Cold | Default settings loaded, before the first contact |
| Contact | Left edge raised from 50% to 80%, finger still down |
| Ready | Finger lifted, level restored and 100 warm-up cycles completed |
| After | One second idle after the timed burst |

Each cycle swipes up and down on both edges and cancels a fifth stroke with a split multi-contact report. The engine checks the resulting levels. The clock advances 8 ms per report while the replay runs at full speed. The timed burst covers 100 batches of 100 cycles, or 1,320,000 reports. The p50 and p95 timings cover whole batches, including frame construction and level checks.

Compare the highest sampled proportional set size (PSS) with the 20 MiB target. PSS apportions shared pages among processes. A brief peak between samples can go unseen. Resident set size (RSS) counts shared pages in full. Linux estimates peak RSS separately in `VmHWM`, which can undercount even a measured sample. Zero CPU ticks during either one-second wait means the counter detected no activity at that resolution.

The [workflow](../.github/workflows/engine.yml) reports the numbers for relevant pull requests and manual runs. Compare runs on similar hardware. A desktop window, device reader and real input latency need separate measurements.

## Find the right file

| Change | Start here |
| --- | --- |
| Main window, Preview state or settings | [main.tsx](../frontend/main.tsx), [preferences.tsx](../frontend/preferences.tsx) |
| Touchpad drawing and boundaries | [surface.tsx](../frontend/surface.tsx), [controls.tsx](../frontend/controls.tsx) |
| Calibration or extra zones | [calibration.tsx](../frontend/calibration.tsx), [zones.tsx](../frontend/zones.tsx) |
| Browser gesture model | [model.ts](../frontend/model.ts) |
| Input and gesture rules | [input.rs](../src-tauri/src/input.rs), [gesture.rs](../crates/gliscor-core/src/gesture.rs) |
| Shared frame processing and replay | [preview.rs](../crates/gliscor-core/src/preview.rs), [replay.rs](../crates/gliscor-core/src/replay.rs) |
| Slint window, controls and shared settings | [native.rs](../src-tauri/src/native.rs), [editor.rs](../native/editor.rs), [session.rs](../src-tauri/src/session.rs) |
| Tauri commands, tray and startup | [desktop.rs](../src-tauri/src/desktop.rs), [config.rs](../src-tauri/src/config.rs) |
| Device output and readback | [Architecture](architecture.md) |
| Snapshot timing, payload size and CPU use | [Windows IPC benchmark](../benchmarks/ipc/README.md) |

Use the lockfiles checked into the repository. Regenerate an affected lockfile with the corresponding package manager when changing dependencies. Confirm the locked build on Windows before release.
