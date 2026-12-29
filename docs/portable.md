# Gliscor for Windows

Use Windows 11 x64 with a Windows Precision Touchpad. The Tauri fallback also needs WebView2. This portable development build is unsigned.

## Before opening

Keep the extracted files together. To compare the executable with the included checksum, run this in PowerShell from the extracted folder.

```powershell
(Get-FileHash -Algorithm SHA256 -LiteralPath .\Gliscor.exe).Hash -eq (Get-Content -Raw -LiteralPath .\SHA256.txt).Trim()
```

If this prints False, stop and check the download. The checksum does not prove the origin of the ZIP.

## First swipe

1. Quit an older Glider or Gliscor copy. Open `Gliscor.exe` and choose Preview.
2. Slide one finger upward inside the left edge for volume. Try the right edge for built-in brightness. In Preview only the meters move.
3. Select an edge to adjust its width, sensitivity or direction. Apply or discard changes before switching to Live.
4. Select Live to control Windows and minimize the app. Use the tray’s Switch to preview command to pause, or Quit to exit.

To add media controls or a shortcut, choose Try zones in Preview. Assign a top or bottom strip, test it and choose Keep zones, then Apply changes. In Live, keep the intended window focused until a shortcut finishes. A last-moment switch can redirect keys.

If the pointer is held, lift your finger or press Esc. If a control stops responding, lift all fingers and try again. Brightness requires a compatible built-in panel.

## Moving or upgrading

Slint and the Tauri fallback from the same run share saved settings, including Remember Live. Extract them into separate folders. Switch to Preview, quit from the tray and open `Gliscor.exe` in the other folder.

Disable **Start at sign-in** and select **Apply changes** before moving the program. Re-enable it from the copy you want Windows to open and select **Apply changes** again. Back up `%APPDATA%\dev.harshitthek.glider\settings.json` before switching between versions. The settings directory deliberately keeps the old name.

See the included LICENSE and THIRD-PARTY-NOTICES.txt. You need written permission before monetizing Gliscor.

[User guide](https://github.com/harshitthek/Gliscor/tree/main/docs) · [Support](https://github.com/harshitthek/Gliscor/blob/main/SUPPORT.md) · [Private security report](https://github.com/harshitthek/Gliscor/security/advisories/new)
