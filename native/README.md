# Gliscor for Windows with Slint

This opt-in build for [#59](https://github.com/harshitthek/Gliscor/issues/59) uses Winit, Slint’s software renderer and the same Rust input, gesture, Windows output and settings code as Gliscor. The default build still uses Tauri. Close one app before starting the other. Both use the same single-instance mutex.

## Try the comparison build

1. Extract the entire Windows test ZIP. Check the SHA-256 of `Gliscor-Slint.exe` against `SHA256.txt`.
2. On first launch the app reads the existing settings in `%APPDATA%\dev.harshitthek.glider` and starts in Preview. Apply changes saves a separate `slint\settings.json` under that directory. Keep the original file in place.
3. Try both edges, the boundary handles, calibration, shortcuts and cursor hold in Preview. Live changes actual Windows levels and can send keyboard shortcuts to the active app. Switch back to Preview from the tray before closing.
4. Leave **Start at sign-in** unchanged during comparisons. Enabling it points the Windows startup entry at this copy. To revert that change, disable the option here and re-enable it in the original app. Keep the original ZIP for rollback.

## Build and check

Use a Windows MSVC runner. Generate the application icon with the existing frontend setup. Run these commands from this directory after resolving the standalone Cargo lockfile.

```powershell
cargo build --release --locked
cargo test --release --locked
./target/release/gliscor-slint.exe --verify-ui | Out-Host
python -B check_captures.py captures
```

The visual test runs without the HID reader, tray, startup registration, device writes or settings I/O. It writes 23 views at each of two sizes in `captures`. The checks cover settings, the edge selectors, Shift, high contrast and the waveform when switching from 28% volume to 82% brightness. The picker sequence covers hover, press, opening the list, moving the highlight with the keyboard and mouse, Escape, selection and reduced motion. Compare them with the Tauri reference screens at the same display scale. The shared engine has independent regression tests. A passing image check alone cannot establish parity in screen reader behavior, physical input, swipe latency or memory use.

Repeat the [seven workloads](https://github.com/harshitthek/Gliscor/tree/6a6a3405db0f39b4681e8f406ad64d517e897b44/benchmarks/native-ui) four times each on the same laptop. Alternate the two builds and include all WebView2 children in Tauri measurements. Record the monitor scale, power mode, release revision and process tree. Report private working set before, during and after swipes and while minimized, idle and active CPU, time to first usable window and indicator latency separately. Report accessibility and physical-device findings under #38.

The Help screen includes Slint’s AboutSlint widget. See the [Slint desktop license](https://slint.dev/legal/royalty-free/) for its attribution terms.
