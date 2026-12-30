# How a swipe reaches Windows

The Slint window and the Tauri fallback display the same Rust runtime state. The native input thread keeps processing contacts when the window is minimized. Dragging the on-screen pad in a browser uses a separate simulation.

```mermaid
flowchart TD
    HID["Windows Raw Input"] --> Frames["Decode HID reports into contact frames"]
    Frames --> Gesture["Choose an edge and count movement"]
    Gesture --> Runtime["Rust runtime"]
    Runtime --> Preview["Preview levels and guides"]
    Runtime --> Queue["Live adjustment queue"]
    Queue --> Audio["Default audio endpoint"]
    Queue --> Panel["Built-in panel via WMI"]
    Runtime --> Commands["Live command queue"]
    Commands --> Media["Windows media session"]
    Commands --> Audio
    Commands --> Keys["Keyboard shortcut"]
    Reader["Isolated level reader"] --> Runtime
    Runtime --> UI["Slint presenter or Tauri with React"]
    Runtime --> Meter["Windows level meter"]
    UI -->|Settings and mode changes| Runtime
```

## Shared gesture processing

Slint, Tauri and the standalone benchmark depend directly on
[`gliscor-core`](../crates/gliscor-core/src/lib.rs). The library handles contact frames, calibration,
gesture recognition and Preview levels. [Replay](../crates/gliscor-core/src/replay.rs)
accepts a source ID, an elapsed time in milliseconds and a frame. It starts at
50% on both meters and ignores sign-in, Live and pointer hold preferences.
It never opens a device or reads a settings file.

Call `Replay::tick` between reports to display a corner hold at 500 ms. A gap
of 250 ms since the last complete frame cancels the contact before a hold can
appear. A split report cancels the swipe immediately and keeps the last complete
set of dots visible until the next complete frame or that timeout.

A swipe belongs to the pad that reported the first contact. An empty report
from another pad cannot end the swipe or extend its timeout. A competing
touch, click or partial report cancels the swipe. Each involved pad must
report its own clean lift, in either order. Windows keeps at most two HID decoders so switching
between two pads preserves each unfinished frame. A device change notification
resets both decoders. Calibration starts over when the user changes pads.

The [Windows desktop](../src-tauri/src/desktop.rs) supplies physical frames.
Both paths use [the same snapshot update](../crates/gliscor-core/src/preview.rs).
In Preview a swipe changes a simulated level or displays a command. In Live
the update returns an action to the Windows runtime for delivery. The Windows
runtime also handles delayed writes, typing, calibration sessions and pointer
hold timing.

## Follow one swipe

1. [Input](../src-tauri/src/input.rs) reconstructs complete frames. A pad can split one multi-finger frame across reports. The runtime can cancel as soon as a second finger is known, without displaying successive partial contact sets.
2. [Gesture recognition](../crates/gliscor-core/src/gesture.rs) picks candidates at touch-down. [Regions](../crates/gliscor-core/src/gesture/zones.rs) describe the same boundaries the zone guide draws. A dominant direction resolves an overlap. A center start cannot acquire an edge later.
3. The recognizer rounds travel in millionths of the pad dimension. It subtracts the previously emitted whole steps from the new total. At Normal speed a half-height swipe gives 15 whole steps of two points each, regardless of how many reports delivered the movement.
4. In Live, the [runtime](../src-tauri/src/runtime.rs) queues the action. [Delivery](../src-tauri/src/runtime/delivery.rs) combines adjustments within a swipe and preserves reversals near 0 and 100. A worker reads the starting level and rechecks the ticket before writing.
5. [Windows output](../src-tauri/src/output.rs) adjusts the default audio endpoint or the built-in panel. [The level monitor](../src-tauri/src/runtime/levels.rs) rejects readings superseded by a newer request or write. The [Slint presenter](../native/presenter.rs) or [React window](../frontend/main.tsx) receives the latest snapshot.

## Desktop updates

The [Slint desktop](../src-tauri/src/native.rs) reads state directly in Rust. It wakes on contact and updates its controls without sending JSON through a WebView. Both Windows builds use [the same settings and mode changes](../src-tauri/src/session.rs).

While visible, the Tauri fallback waits 40 ms between polls. It sends the revision of the
last snapshot it displayed. [Rust](../src-tauri/src/snapshots.rs) compares the complete
JSON after releasing the input lock. It returns `null` only when the content and
revision both match. Otherwise the reply contains a revision and the full snapshot.
The cache holds one snapshot in memory.

An unchanged reply skips the React update and still counts as a newer read.
The first poll after opening the window, a failed read or a mode change requests
the full snapshot. Settings and calibration commands keep their full replies.
Hidden windows skip polling while native input continues.

## Media and shortcuts

The [command worker](../src-tauri/src/runtime/commands.rs) handles discrete actions separately from level adjustments. It preserves the order of up to 16 pending commands. Each expires after 500 ms, including time already spent in the Windows message queue.

The [Windows output code](../src-tauri/src/output/commands.rs) checks the media session before playback requests. The input thread counts foreground changes, so leaving and returning to the same window can invalidate a queued shortcut. The worker checks the window again just before sending keys. Windows can still change focus between that check and delivery.

## Interruptions

| Boundary | Behavior |
| --- | --- |
| 250 ms without a valid report during contact | Cancel the gesture, clear the displayed contacts and require lift. |
| Normal lift | Let the final pending level finish. |
| Click, extra finger or changed contact | Reject the contact and discard its pending adjustment. |
| Lock, suspend or device transition | [Lifecycle signals](../src-tauri/src/lifecycle.rs) invalidate earlier work. An operation Windows already accepted may still finish. |
| Blocked level query | [The reader](../src-tauri/src/output/probe.rs) runs in a child process with a four-second request deadline. A failed reader can be replaced. |

The action worker schedules writes at least 16 ms apart. Actual response time also depends on the device. [Pointer hold](../src-tauri/src/input/pointer.rs) checks device isolation and gesture state separately so a slow output cannot keep the cursor held.

## Configuration boundaries

The tray and output workers use applied settings. An unsaved Preview draft can change recognition without writing preferences. The calibration and zone guides reject stale requests after a focus or mode change. [Configuration](../src-tauri/src/config.rs) decodes older formats without writing on load.

[Development setup](development.md) · [Test fixtures](testing.md)
