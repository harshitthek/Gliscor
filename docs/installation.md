# Install Gliscor on Windows

Use Windows 11 x64 with a Windows Precision Touchpad for the Slint desktop. Glider v0.1 and the Tauri fallback also need the Microsoft Edge WebView2 Runtime. [Check your hardware](compatibility.md) before troubleshooting individual actions.

## Choose a build

| | Glider v0.1 | Gliscor development build |
| --- | --- | --- |
| Source | [Published release](https://github.com/harshitthek/Gliscor/releases/tag/v0.1) | [Windows build on main](https://github.com/harshitthek/Gliscor/actions/workflows/windows.yml?query=branch%3Amain) |
| ZIP | `Glider-v0.1-Windows-x64.zip` | `Gliscor-Windows-x64.zip` |
| Program | `Glider.exe` | `Gliscor.exe` |
| Edge settings | Shared width, speed and direction | Independent or linked edges |
| Calibration and extra zones | Unavailable | Guided calibration and a Preview map |

For a development build, sign in to GitHub, open a successful **push** run on `main`, scroll to **Artifacts** and download **Gliscor-Windows-x64**. Pull requests do not publish the portable ZIP. Artifacts expire after 14 days. Check a newer push if the download has expired.

All builds are unsigned. Download from a trusted source and follow your device’s security policy. Extract the whole archive to a folder you intend to keep.

## Switch between Slint and Tauri

Download `Gliscor-Windows-x64` for Slint or `Gliscor-Tauri-Windows-x64` for Tauri from the same run. Extract them into separate folders. Both contain `Gliscor.exe`.

1. Switch to Preview before quitting, especially if **Remember Live** is on. Disable **Start at sign-in** and apply if you want to move startup to the other copy.
2. Quit Gliscor from the tray and open the other copy. Both builds read and save `%APPDATA%\dev.harshitthek.glider\settings.json`. Changes you apply in either window carry over.
3. Re-enable **Start at sign-in** from the copy you want Windows to open and select **Apply changes**.

If you tested an earlier Slint build, your separate `slint\settings.json` stays intact. Slint reads that file in Preview only when the shared file is missing. An unreadable shared file opens recovery instead. Back up both files before changing versions.

## Verify the download

For the published v0.1 ZIP, run this in the folder containing the archive. These commands only read files.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\Glider-v0.1-Windows-x64.zip
```

Compare the result with the digest on the [release page](https://github.com/harshitthek/Gliscor/releases/tag/v0.1).

For the development build, open PowerShell in the extracted folder containing `Gliscor.exe`. This check covers the executable inside the archive.

```powershell
$expected = (Get-Content -Raw -LiteralPath .\SHA256.txt).Trim()
$actual = (Get-FileHash -Algorithm SHA256 -LiteralPath .\Gliscor.exe).Hash
$actual -eq $expected
```

If the result is `False`, stop and check the download. A matching hash confirms agreement with the included checksum. It does not authenticate a replacement archive containing its own checksum.

## First launch

1. Open the executable. A fresh configuration starts in **Preview**. Place one finger near the left edge of the physical pad and move up.
2. Look for a moving contact and a rising volume meter. Move down the right edge to lower the brightness meter. Your Windows levels stay unchanged.
3. Select **Live** when you’re ready to control Windows. The development build requests device readings immediately. In Glider v0.1 the meters show dashes until you successfully adjust each level.

If nothing moves, follow [the input checks](troubleshooting.md#no-touch-appears).

## Upgrade from Glider

Quit the old copy first. Glider and Gliscor share `%APPDATA%\dev.harshitthek.glider\settings.json`. Back up that file before trying a newer build. The first save upgrades older formats, which can prevent an older executable from reading the file.

If you previously enabled **Start at sign-in**, turn it off and apply, then turn it back on and apply from the new executable. This updates the registered path. To roll back, quit Gliscor before restoring the old settings backup and opening the older executable.

## Remove the portable app

Turn off **Start at sign-in** and apply the change. Quit Gliscor from the tray, then remove the extracted application folder. The settings directory is separate. Keep it if you want to reuse your preferences.
