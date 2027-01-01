# Hardware compatibility

## Compare platforms

In **Preview**, swipes change the meters inside Gliscor. **Replay** simulates a swipe. **Pad** uses physical touchpad input. **Live** controls the system. **Hold** keeps the pointer still during a Live swipe on compatible hardware.

| Mode | Win 11 | Linux | macOS |
| --- | --- | --- | --- |
| Replay | No | [Yes](linux.md#linux-preview) | [Yes](macos.md#try-it-on-a-mac) |
| Pad | [Yes](installation.md#first-launch) | [Yes](linux.md#preview-a-physical-swipe) | [Trial only](macos.md#focused-trackpad-trials) |
| Live | [Yes](testing.md#physical-windows-checklist) | No | No |
| Hold | [Yes](testing.md#physical-windows-checklist) | No | No |

**Windows 11 x64 · Released.** [Install from the Store or choose a portable ZIP](installation.md#choose-a-build). Both v0.2 desktop builds use a physical Precision Touchpad in Preview. For simulation without a pad, drag the strips in the separate [browser demo](development.md#browser-demo-and-tauri-frontend). Slint’s [background mode](configuration.md#background-mode) is in development on `main`.

**Linux x86-64 · Development preview.** [Build a DEB, RPM or Nix package](linux.md#experimental-targets). Replay needs no touchpad access. For physical Preview, use an active session and select one Type B touchpad with existing read access. Leave device permissions and groups unchanged. Hardware coverage on Wayland and X11 is [still under test](https://github.com/harshitthek/Gliscor/issues/48).

**macOS on Apple Silicon · Development preview.** [Build Gliscor.app](macos.md#build-on-a-mac) for simulated swipes. Leave Input Monitoring and Accessibility permissions unchanged. Physical input runs only in a separate diagnostic. The [focused trial](macos.md#focused-trackpad-trials) and [passive comparison](macos.md#compare-with-another-app) measure which touches reach it. Neither enables Live. Intel Macs remain untested.

Treat unlisted architectures and unverified device combinations as untested. A successful build alone cannot confirm physical input.

## Windows hardware checks

A moving dot confirms that Gliscor saw a contact. Check each Live action separately.

- **Desktop.** Open Gliscor and look for the touchpad diagram. Only Tauri and Glider v0.1 need WebView2.
- **Touchpad.** Move one finger and lift. The dot should follow your finger and disappear on lift. Gliscor needs HID contact data from the pad. A mouse drag in the browser cannot verify that.
- **Volume.** Check the Live reading against the Windows volume slider for the default multimedia playback device.
- **Brightness.** Check the laptop’s built-in panel. It must support Windows Management Instrumentation (WMI) brightness controls. A panel can report its level and still reject changes. External monitors are unsupported.
- **[Pointer hold](configuration.md#pointer-hold).** Open **Windows settings** in Gliscor. The hold switch explains when Gliscor cannot isolate the pad. An external mouse, virtual pointer or pointing stick can prevent hold while volume and brightness still work.
- **On-screen meter.** Enable **Show level on screen** in Live and make a small adjustment. High contrast uses solid system colors.

## Report a device

[Submit a compatibility report](https://github.com/harshitthek/Gliscor/issues/new?template=hardware_compatibility.yml) with the laptop model, Windows build, Gliscor version, other pointing devices and which checks you tried. Omit serial numbers and raw input data.
