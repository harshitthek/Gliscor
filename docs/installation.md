# Install Gliscor on Windows

Use Windows 11 x64 with a Windows Precision Touchpad for the Slint desktop. Glider v0.1 and the Tauri fallback also need the Microsoft Edge WebView2 Runtime. [Check your hardware](compatibility.md) before troubleshooting individual actions.

## Choose a build

Install Gliscor from the [Microsoft Store](https://apps.microsoft.com/detail/9PPQ7Z35G717) or choose a portable ZIP from [GitHub Releases](https://github.com/harshitthek/Gliscor/releases). The ZIP checks below apply to portable downloads. Both v0.2 builds support independent edge settings, guided calibration, extra zones and Live controls.

[Linux](linux.md#experimental-targets) and [macOS](macos.md#build-on-a-mac) have development previews only. [Compare input support](compatibility.md#compare-platforms) before building.

| Windows ZIP | Program |
| --- | --- |
| [Slint v0.2](https://github.com/harshitthek/Gliscor/releases/download/v0.2/Gliscor-v0.2-Slint-Windows-x64.zip "Gliscor-v0.2-Slint-Windows-x64.zip") (default) | `Gliscor.exe` |
| [Tauri v0.2](https://github.com/harshitthek/Gliscor/releases/download/v0.2/Gliscor-v0.2-Tauri-Windows-x64.zip "Gliscor-v0.2-Tauri-Windows-x64.zip") (fallback) | `Gliscor.exe` |
| [Glider v0.1](https://github.com/harshitthek/Gliscor/releases/tag/v0.1 "Glider-v0.1-Windows-x64.zip") (shared edge settings) | `Glider.exe` |

The portable executables are unsigned in Windows. Windows may show an unknown publisher. For v0.2, [verify the ZIP’s Sigstore signature](windows-signing.md) before extracting the whole archive to a folder you intend to keep.

## Windows development builds

For [background mode](configuration.md#background-mode), choose the Slint build from `main`. This feature arrived after the v0.2 ZIPs.

Sign in to GitHub and open a successful [Windows build on main](https://github.com/harshitthek/Gliscor/actions/workflows/windows.yml?query=branch%3Amain) from a push. Under **Artifacts**, download **Gliscor-Windows-x64** for Slint or **Gliscor-Tauri-Windows-x64** for Tauri. Pull requests do not publish the portable ZIP. Artifacts expire after 14 days.

## Switch between Slint and Tauri

These steps cover the two portable builds. Use the same release or the same development run for both. Extract them into separate folders. Both contain `Gliscor.exe`.

1. Switch to Preview before quitting, especially if **Remember Live** is on. Disable **Start at sign-in** and apply if you want to move startup to the other copy.
2. Quit Gliscor from the tray and open the other copy. Both builds read and save `%APPDATA%\dev.harshitthek.glider\settings.json`. Changes you apply in either window carry over.
3. Re-enable **Start at sign-in** from the copy you want Windows to open and select **Apply changes**.

If you tested an earlier Slint build, your separate `slint\settings.json` stays intact. Slint reads that file in Preview only when the shared file is missing. An unreadable shared file opens recovery instead. Back up both files before changing versions.

## Verify the download

Open PowerShell in the folder containing your download. For the Tauri build, substitute its filename in this command.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\Gliscor-v0.2-Slint-Windows-x64.zip
```

Compare the result with the SHA-256 for that ZIP on the [release page](https://github.com/harshitthek/Gliscor/releases). If it differs, stop and check the source of your download.

For either v0.2 build or a development build, open PowerShell in the extracted folder containing `Gliscor.exe`. This check covers the executable inside the archive.

```powershell
$expected = (Get-Content -Raw -LiteralPath .\SHA256.txt).Trim()
$actual = (Get-FileHash -Algorithm SHA256 -LiteralPath .\Gliscor.exe).Hash
$actual -eq $expected
```

If the result is `False`, stop and check the download. A matching hash confirms agreement with the included checksum. It does not authenticate a replacement archive containing its own checksum.

## First launch

1. Open Gliscor. A fresh configuration starts in **Preview**. Place one finger near the left edge of the physical pad and move up.
2. Look for a moving contact and a rising volume meter. Move down the right edge to lower the brightness meter. Your Windows levels stay unchanged.
3. Select **Live** when you’re ready to control Windows. Gliscor requests device readings immediately. In Glider v0.1 the meters show dashes until you successfully adjust each level.

If nothing moves, follow [the input checks](troubleshooting.md#no-touch-appears).

## Upgrade from Glider

Quit the old copy first. Glider and Gliscor share `%APPDATA%\dev.harshitthek.glider\settings.json`. Back up that file before trying a newer build. The first save upgrades older formats, which can prevent an older executable from reading the file.

If you previously enabled **Start at sign-in**, turn it off and apply, then turn it back on and apply from the new executable. This updates the registered path. To roll back, quit Gliscor before restoring the old settings backup and opening the older executable.

## Remove the portable app

Turn off **Start at sign-in** and apply the change. Quit Gliscor from the tray, then remove the extracted application folder. The settings directory is separate. Keep it if you want to reuse your preferences.
