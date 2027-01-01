# Troubleshooting

[Check your platform and build](compatibility.md#compare-platforms) first. Only the Windows desktop has Live controls.

- **Linux development preview.** Try **Replay swipe**. For [physical input](linux.md#preview-a-physical-swipe), choose a readable Type B touchpad again after switching windows or waking the computer. Keep the existing permissions.
- **macOS development preview.** Use [Replay swipe](macos.md#try-it-on-a-mac) in Gliscor.app. Physical touches require the [separate diagnostic](macos.md#focused-trackpad-trials). Leave Input Monitoring and Accessibility permissions unchanged.

The checks below are for Windows. Start in **Preview** and lift all fingers. If the contact dot follows your finger, check the gesture and action settings. If the dot never appears, start with the input device.

## No touch appears

1. Open Gliscor from Start for the Store app, `Gliscor.exe` for a v0.2 ZIP or development build, or `Glider.exe` for v0.1. The desktop app reads the physical touchpad. The browser demo responds to mouse drags on the drawing.
2. Confirm the touchpad is enabled in Windows. An attached mouse can affect whether Windows keeps the pad enabled.
3. Move one finger across the middle of the pad. Look for the contact dot, then lift. A center start should leave both meters alone.
4. If the problem began after sleep or a device change, lift completely and start a new swipe. If needed, quit from the tray and reopen the app.

If the status still says **Touchpad input unavailable**, [report the device](../SUPPORT.md) with the exact status text.

## The dot moves but the meter stays still

Check the selected action and make sure your first contact lands inside the strip. Move straight along it. A second finger, a physical click, too much sideways motion or a typing pause can reject the entire contact. Try widening just that edge or [calibrating it](calibration.md).

If accidental swipes happen while typing, try a 300 ms **Pause after typing** as a starting point. Reduce it if deliberate swipes are ignored.

## Brightness is unavailable

An ellipsis means the first check is still running. A dash means Windows supplied no usable reading. Switching back to the window requests a fresh reading.

- Check the built-in screen and the Windows brightness slider. External displays use a different control path.
- If a level appears but a swipe reports **Could not set brightness on the built-in display**, record whether the actual screen changed. The panel can accept reads and reject writes, or apply changes with a delay.
- If the displayed level differs slightly, compare with the value Windows reports. Some panels support only certain steps.

You can assign volume to either edge and disable the other one.

## Volume changes but I hear nothing

Check the Windows default audio output and mute state. A crossed-out speaker means mute is active. A volume swipe preserves mute. After changing Bluetooth or USB outputs, lift and begin a fresh swipe.

## Media or shortcuts do nothing

In Preview, confirm that the strip shows the expected command. Choose **Keep zones**, **Apply changes** and **Live**. For playback, start a track in a player with Windows media controls. Some players allow pause but cannot seek. Check which player Windows is controlling.

For a shortcut, release the modifiers and focus the receiving app before touching the pad. A window switch, Esc or a delay can cancel a pending action. If Gliscor reports that window tracking is unavailable, restart Gliscor. Check what the app actually received before repeating a gesture.

## The pointer still moves

In **Preview**, the pointer always moves. Look for **Would hold pointer** during a swipe. If it never appears, check that the edge has an action and its [hold switch](configuration.md#pointer-hold) is on. Apply the changes before testing in **Live**.

The default hold starts after 4% vertical travel. To minimize initial movement, select **On touch** and **0 ms**. Windows can deliver movement before Gliscor sees the first touch report. At an overlapping corner, Gliscor also waits for the swipe direction.

An external mouse, virtual device or separate pointing stick can make the switch unavailable in Live. Gliscor leaves the cursor free when it cannot distinguish the input sources. A gap of 250 ms without a complete touch report also releases the pointer.

Lift your finger or press Esc to release a hold. Use the tray’s **Switch to preview** to pause adjustments.

## Saved settings unavailable

Gliscor opens in Preview if it cannot read the file. Quit and copy `%APPDATA%\dev.harshitthek.glider\settings.json` somewhere safe before deciding whether to replace it. If a newer build created the file, try that version first.

To start fresh, open **Recover settings** and review the defaults. **Back up and replace** preserves the unreadable bytes in `settings.json.backup` before writing a new file. If a different backup already exists, move it somewhere safe before retrying. Recovery needs a writable settings directory.

## Live is unavailable

Finish calibration or close the zone editor. Apply or discard the draft, and resolve any settings recovery prompt. If a save failed, read the current mode before retrying. A pause can take effect even if remembering it for next time fails.

[Ask for help](../SUPPORT.md) · [Back to the guide](README.md)
