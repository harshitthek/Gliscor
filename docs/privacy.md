# Privacy and permissions

## Linux and macOS Preview

Simulated replay needs no device access. On Linux, **Choose touchpad** lists
candidate names. Selecting one starts read-only Preview until you stop it,
leave the window or the session ends. Contact positions and meter values
stay in memory. The app does not save your device choice. macOS uses
simulated swipes only.

## Windows

Gliscor needs to see touchpad contacts when another application has focus. Minimize the window to keep it running. **Preview** pauses system adjustments while keeping touch input available for the meters and guides. **Quit** in the tray stops the app.

| Data | Purpose | Lifetime |
| --- | --- | --- |
| Touch positions, contact IDs and timing | Detect an edge, track travel and cancel uncertain input | In memory during recognition and display |
| Calibration samples | Estimate the width and sensitivity for one edge | In memory until the guide ends. Applying the result saves the settings. |
| Keyboard activity | Pause after typing, recognize Esc and check held keys before a shortcut | The typing guard keeps the last keypress time. It does not save the text you type. |
| Foreground changes | Cancel pending commands when the active window changes | A counter tracks switches. Live zones compare window and process IDs in memory. |
| Media session | Send playback requests and check supported controls and seek limits | Queried when a command runs |
| Pointer device identities | Check whether a movement hook can safely hold the touchpad pointer | In memory for the current device setup |
| Volume, mute and brightness readings | Show actual levels and calculate Live changes | Runtime state |
| Preferences and remembered mode | Restore the next session | `%APPDATA%\dev.harshitthek.glider\settings.json` |

The current app has no account or analytics service. Its gesture processing and Windows controls run locally. The optional **Start at sign-in** setting registers the current executable with Windows. Turning it off and applying removes that registration.

In Live, a second `Gliscor.exe` process may appear. It runs the isolated level reader, which queries the current audio output and laptop panel. It does not open a second desktop window or adjust levels.

## When asking for help

Issue reports are public. Share a model name and the observed behavior. Crop unrelated windows and keep raw input captures, device paths and personal information out of reports. Use [private reporting](../SECURITY.md) for a possible vulnerability.

[Architecture](architecture.md) · [Settings and recovery](configuration.md#saved-settings)
