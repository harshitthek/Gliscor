# Configure Gliscor

On a fresh setup the left edge controls volume and the right edge controls brightness. Both start 12% wide at Normal sensitivity. You can tune each side separately.

## Change an edge

1. Select **Left** or **Right**. Use the action menu beside its meter to choose **Volume**, **Brightness** or **Disabled**.
2. Drag the boundary on the pad, or use **Edge width**. Each strip can occupy 6–22% of the pad width. Narrow it if normal pointing starts too many adjustments.
3. Choose **Sensitivity** and, if needed, **Reverse direction**. Reversing makes a downward swipe increase the level.
4. Test in **Preview**. Choose **Apply changes** to save or **Discard** to return to the applied settings.

**Link from left** copies the selected left edge’s width, speed and direction to the right. Select the right edge to copy in the other direction. Choose **Linked** to separate them again. **Swap actions** exchanges volume and brightness assignments without moving the tuning.

To adjust a boundary by keyboard, press Tab until the boundary is focused. Use the arrow keys, Home for 6% or End for 22%. Esc cancels a drag.

In **Live**, unsaved edits do not affect Windows. The handles show proposed widths while the shaded strips and meters follow saved settings. Resolve pending changes in Preview before switching to Live.

## Sensitivity

Each complete step moves the requested level by two percentage points. Gliscor counts distance from the start of the swipe, independent of how many reports the pad sends.

| Speed | Pad height per step | Change for a half-height swipe |
| --- | ---: | ---: |
| Slowest | 6% | 16 points |
| Slow | 4.5% | 22 points |
| Normal | 3.2% | 30 points |
| Fast | 2.4% | 40 points |
| Fastest | 1.8% | 54 points |

These figures assume a straight swipe after activation with room to move before the 0% or 100% limit. Your panel may round to supported levels. [Calibrate an edge](calibration.md) to choose a speed from your usual reach.

## Windows settings

Open the sliders button beside **?**.

![Gliscor Windows settings in the desktop interface with simulated device availability](assets/screenshots/windows-settings.png)

| Option | Default | Behavior |
| --- | --- | --- |
| Show level on screen | On | Shows the requested and reported levels during Live adjustments. The meter disappears after 1.2 seconds. |
| Hold pointer during swipes | Off | [Choose when each edge holds the pointer](#pointer-hold). Clicks and scrolling still pass through. |
| Pause after typing | Off | Ignores contacts that start within 50–1500 ms of a keypress, in 50 ms increments. Set to zero to disable. |
| Start at sign-in | Off | Opens this executable when you sign in. Turn it off before moving the program. |
| Remember Live mode | Off | Restores the last saved mode independently of sign-in. Switching to Preview also pauses the next launch. |

## Background mode

In the Windows Slint development build, right-click the Gliscor tray icon and open **Background mode**. The default is **Off**. With background mode on, finish any guide and apply or discard edits before closing the window. Closing or choosing **Hide to tray** unloads it. Minimizing keeps it in memory.

Choose **Customize shortcuts** to edit the two actions separately. Each accepts Ctrl or Alt, with optional Shift, plus a letter, digit, arrow or F1–F11. Alt+F4 is reserved. **Reset defaults** changes the draft. **Save shortcuts** turns on close to tray and activates both shortcuts. Cancel or press Esc to leave your assignments unchanged.

| Action | Default shortcut |
| --- | --- |
| Hide or show Gliscor | Ctrl+Shift+Z |
| Pause or resume Live | Ctrl+Shift+P |

These keys apply across Windows and can override shortcuts in other apps. If Windows rejects a shortcut or a gesture already uses it, choose another combination. The previous assignments stay active if saving fails. **Close to tray only** releases both keys. Choose **Close to tray and use shortcuts** to reuse the saved assignments.

Click the tray icon, choose **Show Gliscor** or launch Slint again to restore the window. Hiding and restoring keep the current mode and meter settings. **Resume Live** is available only after pausing Live from the tray or its shortcut. Choose **Quit Gliscor** to exit completely.

If **Remember Live mode** cannot save a pause, Gliscor pauses immediately but may still start in Live next time. Choose **Retry saving Preview** in the tray, press the pause shortcut again or select **Preview** to retry before quitting. A retry keeps you in Preview.

Slint saves the background preference separately in `%APPDATA%\dev.harshitthek.glider\slint\background.txt`. Both Windows builds check new gesture shortcuts against the enabled Slint shortcuts before saving. Tauri leaves the tray preference unchanged. To free both keys, choose **Close to tray only** or **Off** in Slint. The v0.2 downloads keep the original close behavior.

## Pointer hold

In **Preview**, open **Windows settings** and turn on **Hold pointer during swipes**. For a stationary cursor on the left edge, move **Travel** all the way left to **On touch** and leave **Delay** at **0 ms**. Switch off **Right edge** if you want ordinary pointer movement there. Swipe with one finger. **Would hold pointer** shows when the hold would start. Preview always lets the pointer move.

Choose **Apply changes** and switch to **Live** to use the rules on a [compatible touchpad](compatibility.md).

See the simulated hold indicator in the [standard window](assets/screenshots/cursor-hold.png) or the [smallest window](assets/screenshots/cursor-hold-compact.png).

| Control | What it changes |
| --- | --- |
| Left edge and Right edge | Each switch covers that side’s assigned actions, including a split lower half. Swapping actions or linking sensitivity leaves the rules on their original sides. |
| Travel | Move vertically by 0–20% of the full pad height. The default 4% matches normal swipe recognition. The setting only changes when the pointer stops. |
| Delay | Wait 0–500 ms in 25 ms steps after reaching the travel threshold. At **On touch**, the wait starts on contact. |
| Hold on top and bottom swipes | Appears when either horizontal strip has an action. By default the pointer stops after a horizontal swipe is recognized. Where two strips overlap, Gliscor waits for a direction before holding. |

Reversing the swipe keeps the hold. Lift, press Esc or add another finger to release it. After an interruption, lift all fingers before starting again. Turning the main switch off keeps your rules. **Reset hold settings** restores both sides to 4% travel with no delay and enables horizontal holds.

## Saved settings

The file is `%APPDATA%\dev.harshitthek.glider\settings.json`. The original identifier keeps existing preferences working after the rename. The development build reads the original flat file and versions 2 through 5. Shared tuning from older versions opens linked. Loading leaves the file untouched.

Custom pointer rules use version 5, even while the main switch is off. With the default rules, saving writes version 3 for standard edges or version 4 for extra zones. To go back to a build that reads only versions 3 and 4, reset the hold rules and apply the changes first.

Back up the file before testing older builds. If Gliscor cannot read it, follow [settings recovery](troubleshooting.md#saved-settings-unavailable).
