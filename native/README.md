# Gliscor for Windows with Slint

The default Windows build uses Winit and Slint’s software renderer. The [Tauri fallback](../docs/installation.md#switch-between-slint-and-tauri) shares the Rust input reader, gesture logic, Windows controls, settings and single-instance lock. Quit the running copy from the tray before switching. Both builds honor Remember Live.

## Build and check

Follow the [Windows build instructions](../docs/development.md#windows-desktop) to generate the icon. Run these commands from `native/` on Windows with Python and Pillow available.

```powershell
cargo build --release --locked
cargo test --manifest-path ../src-tauri/Cargo.toml --release --locked --no-default-features --lib --target-dir target
cargo test --release --locked
$env:SLINT_SCALE_FACTOR = "1"
./target/release/gliscor-slint.exe --verify-ui | Out-Host
python -B check_captures.py captures
```

The first test command runs the shared gesture library with desktop features disabled. The second exercises the Slint controller, settings recovery, command queue and level-reader process. It uses temporary settings and simulated player replies. The reader test starts the Windows executable in helper mode and checks a reply over redirected pipes.

The visual test runs without the HID reader, tray, startup registration, device writes or settings I/O. It writes 23 views at each of two sizes in `captures`. Compare them with the Tauri reference screens at the same display scale. The checks cover settings, Shift, high contrast, zone instructions and both edge selectors. They exercise opening on press, keyboard preview, Escape, click and drag selection.

The verifier logs Slint’s motion preference and enables animations inside its own process for the change from 28% volume to 82% brightness. It checks the starting tilt, an intermediate frame and the settled position. It then checks that reduced motion restores the original tilt immediately. The desktop still follows Windows animation settings. Screen readers, physical input, swipe latency and memory use need separate checks.

Repeat the [seven workloads](https://github.com/harshitthek/Gliscor/tree/6a6a3405db0f39b4681e8f406ad64d517e897b44/benchmarks/native-ui) four times each on the same laptop. Alternate the two builds and include all WebView2 children in Tauri measurements. Record the monitor scale, power mode, release revision and process tree. Report private working set before, during and after swipes and while minimized, idle and active CPU, time to first usable window and indicator latency separately. Report accessibility and physical-device findings under #38.

The Help screen includes Slint’s AboutSlint widget. See the [Slint desktop license](https://slint.dev/legal/royalty-free/) for its attribution terms.
