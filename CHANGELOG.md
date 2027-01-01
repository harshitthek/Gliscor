# Changelog

## [Unreleased]

Linux and macOS remain in Preview. Live controls are available on Windows.

### Added

- Added [background mode](docs/configuration.md#background-mode) to Slint on Windows. The tray can now unload the settings window, bring it back and pause or resume Live with two independently configurable keyboard shortcuts.

## [v0.2] — Windows

Choose Slint for the default interface or Tauri for the previous one. Extract the ZIPs into separate folders. Both use `Gliscor.exe` and share saved settings. [Back up your settings before upgrading from Glider](docs/installation.md#upgrade-from-glider).

### Added

- Added separate width, sensitivity and direction settings for the left and right edges. Link the edges to tune them together.
- Added a three-swipe calibration guide and a Preview map for top, bottom, split-side and corner gestures.
- Added saved zones for media playback, mute, seeking and keyboard shortcuts. Preview shows the command and step count before you enable it in Live.
- Added a tray pause, an on-screen level meter and a typing pause.
- Added optional pointer hold with separate travel and delay settings for each side. Preview shows when a hold would start without blocking movement.
- Added separate options to launch at sign-in and remember Live mode.
- Added a backup step for unreadable settings and a way to retry a failed save.

### Changed

- Made Slint the default Windows download. Kept Tauri available in a separate ZIP with the same settings and executable name.
- Renamed Glider to Gliscor and kept the existing settings directory. The executable is now `Gliscor.exe`.
- Made swipes of the same distance produce consistent steps across different touchpad report rates.
- Changed Live to read levels on entry and after device changes. A late read can no longer replace a more recent swipe.
- Stopped sending the full touchpad state and redrawing the controls when nothing has changed.

### Fixed

- Fixed flicker when a touchpad sends a multi-finger frame in several reports.
- Fixed false brightness failures on panels whose Windows brightness method returns no output.
- Cancelled interrupted gestures on missing input, sleep, session lock and device changes.
- Fixed startup registration checks after moving or renaming the executable.
- Fixed Play / pause for Windows players that expose separate Play and Pause controls.
- Fixed a misleading corner-tap hint when the enabled strips do not overlap.

## [v0.1] — 2026-12-15

First portable Windows release under the name **Glider**. It introduced one-finger volume and brightness swipes, Preview and Live modes, and shared width, speed and direction settings.

[Unreleased]: https://github.com/harshitthek/Gliscor/compare/v0.2...main
[v0.2]: https://github.com/harshitthek/Gliscor/releases/tag/v0.2
[v0.1]: https://github.com/harshitthek/Gliscor/releases/tag/v0.1
