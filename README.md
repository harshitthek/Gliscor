<p align="center">
  <img src="frontend/mark.svg" width="88" height="88" alt="">
</p>

<h1 align="center">Gliscor</h1>

<p align="center">
  Swipe up or down on your touchpad. Left edge for volume, right edge for brightness.
</p>

<p align="center">
  <a href="https://github.com/harshitthek/Gliscor/actions/workflows/windows.yml"><img src="https://github.com/harshitthek/Gliscor/actions/workflows/windows.yml/badge.svg?branch=main" alt="Windows build on main"></a>
  <a href="https://github.com/harshitthek/Gliscor/releases"><img src="https://img.shields.io/github/v/release/harshitthek/Gliscor?label=release&amp;color=51534d" alt="Latest GitHub release"></a>
  <a href="docs/compatibility.md"><img src="https://img.shields.io/badge/Windows_11-x64-343532" alt="Windows 11 x64"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-source_available-b44814" alt="Source-available license"></a>
</p>

<p align="center">
  <a href="https://github.com/harshitthek/Gliscor/releases/download/v0.2/Gliscor-v0.2-Slint-Windows-x64.zip"><img src="https://img.shields.io/badge/Download_Slint-v0.2_ZIP-b44814?style=for-the-badge" alt="Download Slint v0.2 portable ZIP for Windows x64"></a>
  <a href="https://github.com/harshitthek/Gliscor/releases/download/v0.2/Gliscor-v0.2-Tauri-Windows-x64.zip"><img src="https://img.shields.io/badge/Download_Tauri-v0.2_ZIP-51534d?style=for-the-badge" alt="Download Tauri v0.2 portable ZIP for Windows x64"></a>
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9PPQ7Z35G717"><img src="https://get.microsoft.com/images/en-us%20dark.svg" width="161" height="44" align="middle" alt="Gliscor on the Microsoft Store"></a>
</p>

<p align="center">
  <a href="#get-the-windows-app"><strong>Compare builds</strong></a> &nbsp;·&nbsp;
  <a href="docs/installation.md">Installation</a> &nbsp;·&nbsp;
  <a href="docs/README.md">User guide</a> &nbsp;·&nbsp;
  <a href="docs/troubleshooting.md">Troubleshooting</a> &nbsp;·&nbsp;
  <a href="docs/roadmap.md">Roadmap</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/screenshots/preview.png">
    <img src="docs/assets/demos/hero.gif" width="820" alt="In Preview, sliding up the left edge raises volume from 50% to 82%. Sliding down the right edge lowers brightness from 50% to 18%. Both return to 50%.">
  </picture>
  <br>
  <sub>Tauri interface · Preview with simulated touch input · <a href="docs/assets/screenshots/preview.png">Still image</a></sub>
</p>

[Compare platform support](docs/compatibility.md) before downloading. Live controls require Windows. The [Linux](docs/linux.md) and [macOS](docs/macos.md) development builds replay simulated swipes. Linux can also preview one touchpad you already have permission to read.

## Get the Windows app

Gliscor runs on **Windows 11 x64** with a Windows Precision Touchpad. Brightness requires a compatible built-in display.

Install Gliscor from the [Microsoft Store](https://apps.microsoft.com/detail/9PPQ7Z35G717) or choose a portable ZIP from [GitHub Releases](https://github.com/harshitthek/Gliscor/releases). Both ZIPs run without installation.

| Portable download | When to use it |
| --- | --- |
| [Slint v0.2 ZIP](https://github.com/harshitthek/Gliscor/releases/download/v0.2/Gliscor-v0.2-Slint-Windows-x64.zip) | The native Windows interface runs without WebView2. |
| [Tauri v0.2 ZIP](https://github.com/harshitthek/Gliscor/releases/download/v0.2/Gliscor-v0.2-Tauri-Windows-x64.zip) | The previous interface requires Microsoft Edge WebView2. |

Windows may show an unknown publisher for the unsigned portable executables. [Verify the ZIP’s Sigstore signature](docs/windows-signing.md), extract the whole archive and open `Gliscor.exe`. Keep the portable builds in separate folders. They share your settings. Switch to Preview and quit from the tray before opening another build.

[Verify the download, get a development build or upgrade from Glider](docs/installation.md). The steps below apply to Gliscor v0.2.

## Try it in a minute

1. Start in **Preview**. Both meters start at 50%. Slide up the left strip, lift, then slide down the right strip. Only the on-screen meters change.
2. Start in the middle and cross an edge. The meters should stay still. A second finger or a physical click cancels a swipe.
3. Select **Live** to control Windows. Minimize the window to keep swiping. To pause, choose **Switch to preview** from the tray. Closing the window quits Gliscor.

## Make it fit your touchpad

| If you want to… | Try this |
| --- | --- |
| Reach the volume control with your right hand | Choose **Swap actions**. Each edge keeps its own width, sensitivity and direction. |
| Change a level by fewer points per swipe | Lower **Sensitivity** or [calibrate the edge](docs/calibration.md). Each step still changes the level by two percentage points. |
| Avoid accidental changes while typing | Set **Pause after typing** in [Windows settings](docs/configuration.md). |
| Keep the cursor still during a swipe | Choose [pointer hold by edge](docs/configuration.md#pointer-hold). Set **On touch** and **0 ms** for the earliest hold on a [compatible device](docs/compatibility.md). |
| Split a side or assign a corner | Choose **Try zones** in Preview. [See the gesture map](docs/gestures.md). |
| Skip tracks, mute or send a keyboard shortcut | Assign a [media control or shortcut](docs/gestures.md#media-and-shortcuts) to the top or bottom strip. Choose **Keep zones**, then **Apply changes**. |

<p align="center">
  <a href="docs/calibration.md"><img src="docs/assets/screenshots/calibration.png" width="48%" alt="Three recorded swipes suggest a 9% left strip"></a>
  <a href="docs/configuration.md"><img src="docs/assets/screenshots/windows-settings.png" width="48%" alt="Windows settings for the level meter, cursor, typing and startup"></a>
</p>

## How it works

Rust reads touchpad contacts and decides which strip owns each swipe. Slint displays the Windows controls. The Tauri fallback and Glider v0.1 require WebView2. Preview simulates levels and displays commands. In Live, Windows applies the saved actions. [Architecture](docs/architecture.md) · [Privacy and permissions](docs/privacy.md)

## Contribute

[Report a device](https://github.com/harshitthek/Gliscor/issues/new/choose), [build locally](docs/development.md) or read the [contribution guide](CONTRIBUTING.md). For vulnerabilities, [report privately](SECURITY.md).

[Changelog](CHANGELOG.md) · [Test guide](docs/testing.md) · [Release checklist](docs/releasing.md) · [Support](SUPPORT.md)

## License

Gliscor is [source-available](LICENSE). You can fork, modify and contribute. Credit Gliscor when showing or sharing it publicly, identify changes to public versions and [request written permission](SUPPORT.md#permission-to-monetize-gliscor) before monetizing it.
