# Linux Preview

Select **Left edge** or **Right edge**, then choose **Replay swipe**. With the
default tuning the selected meter moves from 50% to 80%. Turn on **Reverse
direction** and replay it to reach 20%. Drag either strip to try your own
motion. Closing the window resets the controls.

Replay and physical Preview use the same Rust recognizer. Mouse dragging
uses the browser demo. Linux Preview never changes system levels, holds
the pointer, sends shortcuts or starts a background service.

## Preview a physical swipe

1. Set the edge width and sensitivity, then choose **Choose touchpad**.
2. Select one touchpad and lift all fingers. Swipe along either edge.
   The dot follows your finger and the meters start at 50%.
3. Choose **Stop preview** to edit settings or use **Replay swipe** again.
   Switching windows also stops physical Preview.

Gliscor lists devices using Linux input and udev metadata. It opens only
the selected device, read-only, with your existing permissions. The device
must report independent contact slots (Type B). If two devices have the
same name, disconnect one and reopen the picker.

Access varies by desktop. If the touchpad is unavailable, keep using
**Replay swipe**. Leave device permissions and groups alone. Gliscor needs
an active login session or a verifiable active virtual terminal. Choose the
device again after unplugging, switching sessions or waking the computer.
An update to the login record also stops Preview, even if you switched
back before the window refreshed.

Report physical results for [Wayland and X11 in #48](https://github.com/harshitthek/Gliscor/issues/48).
Leave out device paths, serial numbers and raw events.

## Experimental targets

These are build targets for x86-64 desktops. Hardware support and distribution
testing are still pending. There is no published Linux release.

| Desktop | Build | What to check |
| --- | --- | --- |
| [Debian 13](https://packages.debian.org/trixie/libwebkit2gtk-4.1-dev) | DEB | GTK 3 and WebKitGTK 4.1 dependencies resolve. |
| [antiX 26 Full](https://antixlinux.com/category/releases/) | The Debian 13 DEB | Verify the package in a normal X11 session using the installed init system. Skip the 32-bit edition. |
| [Fedora 44](https://packages.fedoraproject.org/pkgs/webkitgtk/webkit2gtk4.1-devel/fedora-44.html) | RPM | Try both window sizes in a Wayland session. |
| [NixOS 26.05 or Nix on Linux](https://nixos.org/manual/nixpkgs/stable/) | [default.nix](../default.nix) | Run the wrapped executable from the Nix store. |

## DEB and RPM

Start with stable Rust, Node.js 24, npm and the [Tauri Linux prerequisites](https://v2.tauri.app/start/prerequisites/).
Use the development packages for WebKitGTK 4.1. Build from the repository root.

```sh
npm ci --ignore-scripts --no-audit --no-fund
npm run tauri -- icon frontend/mark.svg
npm run tauri -- build --bundles deb,rpm -- --locked
./src-tauri/target/release/gliscor
```

The unsigned packages are under `src-tauri/target/release/bundle/deb` and
`src-tauri/target/release/bundle/rpm`. Build on the oldest supported base
when sharing a binary. A newer host can introduce newer glibc requirements.
The Linux workflow uses Ubuntu 24.04 and checks the resulting packages in
Debian and Fedora containers. Only a manual run uploads packages.

For a package you built or verified, use the matching command from the
repository root. Select a single file if the folder contains multiple builds.

```sh
# Debian or antiX. Review the proposed packages before installing.
apt -s install ./src-tauri/target/release/bundle/deb/*.deb
sudo apt install ./src-tauri/target/release/bundle/deb/*.deb

# Fedora
sudo dnf install ./src-tauri/target/release/bundle/rpm/*.rpm
```

On antiX, stop if apt proposes removing desktop packages or replacing the
init system. Report the solver output and the antiX edition. Launch
`gliscor` from the desktop session as your normal user.

## Nix

The [project license](../LICENSE) restricts monetization. The package is
marked unfree in Nix. The environment variable below applies only to this
build. Use the Nixpkgs revision from [CI](../.github/workflows/linux.yml)
to reproduce the same package selection.

```sh
NIXPKGS_ALLOW_UNFREE=1 nix-build default.nix
./result/bin/gliscor
```

The derivation reads both lockfiles, builds the frontend and embeds it in
the executable. Launch the wrapper to get the GTK and WebKit environment.

## Verification

The [Linux workflow](../.github/workflows/linux.yml) checks package contents
and runs separate desktop tests. Debian and Fedora containers install the
packages and check for missing libraries. Tauri stamps each executable with
its package type. CI checks that the DEB and RPM markers occupy the same
offset and every other byte matches. Neither container opens a window.

The [desktop check](../.github/linux_preview.py) uses
[WebKitWebDriver](https://github.com/tauri-apps/tauri/tree/dev/crates/tauri-driver)
under Xvfb on Ubuntu. It tests the executable from the DEB and the Nix
launcher separately. Each starts with both meters at 50%. WebDriver clicks
the controls and checks that the center of the Replay button is reachable.
The check measures the webview's content area and compensates for window
borders. The Nix job uses a 96 DPI virtual display with compositing and DMA-BUF disabled.
Keep its memory readings separate from runs with the default renderer.

1. Replay an upward swipe at 920 × 630. The left meter should reach 80%.
2. Reverse the direction at 640 × 490. The left meter should reach 20%.
3. Return to 920 × 630 and alternate directions for 48 more swipes.
   The right meter should stay at 50% and the contact should clear each time.
4. End the WebDriver session and check for leftover processes.
5. Launch Gliscor again under Openbox, outside WebDriver. Use `wmctrl`
   to close the window belonging to that process. Gliscor must exit with
   status zero within ten seconds. The check also fails if an observed
   helper stays running for ten more seconds.

Each replay sends one command. Rust reuses a one-contact buffer and returns
31 levels and one horizontal position. The window rejects a series that starts
away from 50% or places the contact outside the selected strip. Hiding the
window cancels a replay or mouse drag and keeps the last visible level.
Replay honors reduced motion. Only physical Preview polls the selected reader.
The WebKitGTK check opens the picker and cancels without selecting a device.

### Read the Linux memory profile

Search the WebDriver log for `GLISCOR_MEMORY`. The check samples Gliscor and
its helpers at launch, after swipes 1, 2, 3, 10 and 25, and two seconds after
swipe 50. The first three swipes cover both window sizes and the return to
920 × 630. A final reading after 12 seconds of idle time shows what stayed
resident. The tester checks for open `/dev/input` handles at every sample.
The app itself does no profiling.

Each line lists process roles and integer KiB from
[`smaps_rollup`](https://docs.kernel.org/filesystems/proc.html).
`Pss` counts each process's proportional share of resident memory.
`Pss_Anon`, `Pss_File` and `Pss_Shmem` break down that same total when
the kernel reports them. The driver is excluded. Compare only complete
samples (`samples_kib` has `expected` entries) with the same process roles,
renderer, WebKit version and host.

For a longer run, dispatch **Linux Preview** manually or pass `--repeat`
before the binary path in the WebDriver command. This adds 50 swipes at
920 × 630 in the same window, with readings at 75 and 100. Compare 50 and
100 to separate ongoing growth from startup and resize costs. Repeat the
experiment before attributing a difference to a change. A higher second
reading alone cannot establish a leak.

### Desktop checks outside CI

Repeat the two window sizes and 50 swipes on the installed desktop build.
Record the commit, distribution, session type, WebKit version, both memory
readings, any stalls and any processes still running after exit. Use the
[testing tracker](https://github.com/harshitthek/Gliscor/issues/41) for
[Debian](https://github.com/harshitthek/Gliscor/issues/43),
[Fedora](https://github.com/harshitthek/Gliscor/issues/44),
[antiX](https://github.com/harshitthek/Gliscor/issues/45) and
[NixOS](https://github.com/harshitthek/Gliscor/issues/46).

**X11.** Use the Openbox and `wmctrl` check above on the isolated X display.
In an existing X11 session, use the window manager's close button instead
of starting a second window manager.

**Native Wayland.** In a Fedora Wayland session, launch
`GDK_BACKEND=wayland gliscor &` in a terminal and run `app=$!` immediately.
Record the app and WebKit helper PIDs with `pstree -p "$app"` before closing.
Use the window's close button or the compositor's close shortcut. Check that
the app exits within ten seconds, then run `wait "$app"` and `echo "$?"`.
Expect status zero. Within another ten seconds, check each recorded PID with
`ps -p PID -o pid,ppid,comm` and report any surviving process. If the app
hangs, report the timeout before forcing it to quit. Record an XWayland run
separately if the native launch fails.
