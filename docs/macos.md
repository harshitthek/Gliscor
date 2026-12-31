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

## Focused trackpad trials

The [Rust example](../src-tauri/examples/macos_trackpad/main.rs) runs separately
from Gliscor.app. It accepts indirect touches in its key window and sends each
stroke through the same in-memory Preview as replay. Only totals go to stdout.

```sh
cd src-tauri
cargo run --locked --no-default-features --example macos_trackpad -- left-up
```

Run one set per launch, separately for the built-in trackpad and Magic Trackpad.
Mark the same landing points inside the outer 12% of each side. Before **each**
stroke, return the pointer to the same spot in the window and lift all fingers.
Press Space, make one stroke, lift and press Space again, even if nothing moved.
Esc quits.

| Argument | Strokes | Motion |
| --- | ---: | --- |
| `left-up`, `left-down`, `right-up`, `right-down` | 20 each | Straight along the marked edge |
| `center` | 40 | Start and stay in the middle |
| `crossing` | 20 | Start in the middle and enter a strip |

**Correct** counts the first contact. **Complete** also requires lift and, for
edge trials, a level change in the expected direction. A completed `crossing`
must enter either strip. A completed `center` trial must stay outside both.
The final position at lift counts for these two checks. A pause between
events from the same finger keeps the trial active until lift or cancellation.
Missing the initial contact counts as a miss even if motion arrives later.
A center start recognized as an edge counts as a false start.
Run focus loss, resting thumb and second finger checks separately. Each should
cancel the stroke until a new trial.

For [#49](https://github.com/harshitthek/Gliscor/issues/49), report totals per
set, Mac model, macOS build, device, commit and any untested cases. Keep
coordinates and device identifiers private. The [#25](https://github.com/harshitthek/Gliscor/issues/25)
target is at least 19 correct starts in each set of 20 edge strokes and zero
false starts. Missing control contacts leave the result inconclusive.

## Compare with another app

After the focused sets, run the same command with `--compare` appended.
Start a fresh process per device, direction and condition. Use the same Mac
and landing marks. Alternate a focused trial (Space as above) with this trial.

1. Lift all fingers. Press Return to start a passive gesture monitor for up to
   15 seconds. Switch apps with Command-Tab and make one stroke.
2. Switch back by keyboard. Returning ends the trial automatically, as do
   lift, cancellation and timeout. Space stops observation while the window
   is still active. After returning, Space starts a new focused trial.
   Esc and closing the window quit without counting a pending attempt.
3. Check that the totals stop changing. Repeat with the pointer outside the
   window, the window minimized, after waking the Mac and after reconnecting
   the trackpad. Set up each condition before the stroke. For the pointer
   check, move the pointer before arming. Minimize with the window control
   using a mouse.

[AppKit's global monitor](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/EventOverview/MonitoringEvents/MonitoringEvents.html)
only receives events sent to other apps. The diagnostic requests gesture
events only. It never substitutes pointer movement or scrolling for contact.
A duplicate repeats the previous contact identity, event time, phase and
position. Time to first change runs from the reported start to the first
meter change. The mean includes only strokes that changed a meter.

Before scoring, press Return and drag the diagnostic's title bar for more
than 15 seconds. Check that the background trial ends during the drag and
the count stays fixed after release. Restart the example to clear this trial.

Check scrolling, pinch, drag, Spaces and Mission Control separately. Stop at
the first disruption. Verify normal input after stopping and after quitting.
If the observer is unavailable or cannot see first contact, record that limit
and stop. Leave permissions unchanged. For [#50](https://github.com/harshitthek/Gliscor/issues/50)
report both sets of totals by condition, device, macOS build and commit.
Mark unavailable cases untested. [#26](https://github.com/harshitthek/Gliscor/issues/26)
does not enable Live.
