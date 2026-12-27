# Linux Preview

Select **Left edge** or **Right edge**, then choose **Replay swipe**. With the
default tuning the selected meter moves from 50% to 80%. Turn on **Reverse
direction** and replay it to reach 20%. Drag either strip to try your own
motion. Closing the window resets the controls.

The replay button uses the shared Rust recognizer. Mouse dragging uses the
browser demo. Both stay inside the window. Gliscor does not open touchpad
devices, hold the pointer, send shortcuts, change system levels or start a
background service on Linux. Leave device permissions and groups alone.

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
packages and check for missing libraries. Neither container opens a window.

The [desktop check](../.github/linux_preview.py) uses
[WebKitWebDriver](https://github.com/tauri-apps/tauri/tree/dev/crates/tauri-driver)
under Xvfb on Ubuntu. It tests the executable from the DEB and the Nix
launcher separately. Each starts with both meters at 50%. WebDriver clicks
the controls and checks that the center of the Replay button is reachable.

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
Preview honors reduced motion and never polls for desktop snapshots.

At launch and after 50 swipes, the check waits two seconds and sums
[proportional set size](https://docs.kernel.org/filesystems/proc.html)
for Gliscor and its WebKit helpers. It excludes the driver, reports missing
samples and checks for open `/dev/input` handles at those two points.
Compare complete samples on the same host and WebKit version.

### Desktop checks outside CI

Repeat the steps on Debian, Fedora Wayland, antiX Full on X11 and NixOS.
Record the commit, distribution, session type, WebKit version, both memory
readings, any stalls and any processes still running after exit.
Keep these results separate from the Ubuntu Xvfb and container checks in
[issue #22](https://github.com/harshitthek/Gliscor/issues/22).
