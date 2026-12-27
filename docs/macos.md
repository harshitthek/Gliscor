# macOS Preview

Choose **Replay swipe** to try a half-height swipe without granting access to
your trackpad. The window starts in **Simulated Preview**. You can also drag
either strip with the pointer. Quit and reopen to reset the controls.

The app has no Live mode on macOS. It does not open input devices, install
a global listener, change system levels or send shortcuts. It should never
ask for Input Monitoring or Accessibility access.

## Build on a Mac

Use a Mac with the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/),
stable Rust, Node.js 24 and npm. Run these commands from the repository root.

```sh
npm ci --ignore-scripts --no-audit --no-fund
npm run tauri -- icon frontend/mark.svg
npm run tauri -- build --bundles app -- --locked
open src-tauri/target/release/bundle/macos/Gliscor.app
```

This is a development build. There is no signed, notarized download for
macOS. The workflow targets Apple Silicon. Intel Macs remain unverified.

## Try it on a Mac

1. Leave system permissions unchanged. If a prompt appears, decline it and
   record its wording. Check that the app has its icon and both meters read 50%.
2. At the default 920 × 630 size, select the left edge and replay. Expect
   80% on the left and 50% on the right. The contact should clear on lift.
3. Resize to the minimum 640 × 490, turn on **Reverse direction** and replay.
   Expect 20% and 50%. Check that both edges and the replay button remain reachable.
4. With keyboard navigation enabled, tab to **Replay swipe** and press Space.
   Check visible focus. Confirm the system volume and brightness stayed unchanged.
5. Quit with Command-Q and reopen. Check that both levels return to 50%.

Report the commit, Mac model, chip, macOS version, results and prompts in
[the Mac test issue](https://github.com/harshitthek/Gliscor/issues/47).
Leave out serial numbers and personal window titles. A real finger landing
on an edge is a [separate experiment](https://github.com/harshitthek/Gliscor/issues/25).

## Automated checks

The [workflow](../.github/workflows/macos.yml) inspects the executable,
icon, license and notices in Gliscor.app. A separate Rust example uses
the same Preview builder and gesture command to check both sizes and
directions in WKWebView. The example hides the title bar so the runner can
fit a 920 × 630 content area. Gliscor.app keeps the native title bar.
The example drives the controls from JavaScript, closes the window and
runs a second time to check the initial state.
Keyboard navigation and permission prompts still need the manual checks above.
