# Hardware compatibility

These are requirements and limitations of the current Windows build. A visible touch in Preview confirms that the reader saw a contact. Each Live control needs its own check.

| Component | What Gliscor needs | Quick check |
| --- | --- | --- |
| Desktop | Windows 11 x64. WebView2 for Tauri and Glider v0.1 only. | The main window opens and displays the touchpad. |
| Touchpad | A Windows Precision Touchpad that exposes the required HID contact data | A single finger moves the dot in Preview. Lift and the dot disappears. |
| Volume | An available default multimedia playback device | Check the Live reading against the Windows volume slider. |
| Brightness | A built-in panel with compatible Windows Management Instrumentation (WMI) controls | Check the Live reading on the laptop display. A successful read does not guarantee a write. |
| Pointer hold | An identifiable pad and no ambiguous mouse source | Open **Windows settings** in Gliscor. The hold switch explains when the device cannot be isolated. |
| On-screen meter | Live mode and **Show level on screen** | Make a small adjustment. High contrast uses solid system colors. |

External monitors are outside the current brightness implementation. An external mouse, virtual pointer or built-in pointing stick can disable pointer hold while volume and brightness still work. The browser demo accepts mouse drags and cannot establish hardware compatibility.

[Linux Preview](linux.md) on x86-64 and [macOS Preview](macos.md) on Apple Silicon are experimental build targets. Both replay simulated swipes. Linux can also preview one selected Type B touchpad with read access. Live controls require Windows. See [the roadmap](roadmap.md).

## Report a device

[Submit a compatibility report](https://github.com/harshitthek/Gliscor/issues/new?template=hardware_compatibility.yml) with the laptop model, Windows build, Gliscor version, other pointing devices and which checks you tried. Omit serial numbers and raw input data.
