use crate::gesture::zones::{Command, Shortcut};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Sessions,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::{
        Foundation::HWND,
        Media::Audio::{
            eMultimedia, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator,
        },
        System::{
            Com::{CoCreateInstance, CLSCTX_ALL, CLSCTX_INPROC_SERVER},
            WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
        },
        UI::{
            Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::{
                GetForegroundWindow, GetWindowThreadProcessId, EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT,
            },
        },
    },
};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

type Result<T> = std::result::Result<T, &'static str>;
const CANCELLED: &str = "Action cancelled. Try again in the intended window.";
const PLAYER: &str = "No active Windows media session. Start playback in a supported player.";
const UNSUPPORTED: &str = "The active player does not support this action.";
const REJECTED: &str = "The active player did not accept the command.";
const TIMED_OUT: &str = "The player timed out. Check playback before trying again.";
const AUDIO: &str = "Could not toggle mute on the default audio output.";

// The input thread owns the message loop. The callback can run reentrantly,
// so it only records that focus changed, even if the same window is back.
static FOCUS_GENERATION: AtomicU64 = AtomicU64::new(0);

unsafe extern "system" fn focus_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    FOCUS_GENERATION.fetch_add(1, Ordering::Relaxed);
}

pub struct FocusWatch(HWINEVENTHOOK);

impl FocusWatch {
    pub fn install() -> Option<Self> {
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(focus_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.0.is_null() {
            return None;
        }
        FOCUS_GENERATION.store(1, Ordering::Relaxed);
        Some(Self(hook))
    }
}

impl Drop for FocusWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
        FOCUS_GENERATION.store(0, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Destination {
    pub window: usize,
    pub process: u32,
    pub generation: u64,
}

pub fn foreground() -> Option<Destination> {
    unsafe {
        let generation = FOCUS_GENERATION.load(Ordering::Relaxed);
        let window = GetForegroundWindow();
        let mut process = 0;
        if window.0.is_null() || GetWindowThreadProcessId(window, Some(&mut process)) == 0 || process == 0 {
            return None;
        }
        Some(Destination { window: window.0 as usize, process, generation })
    }
}

// Construct, use and release the apartment exclusively on the command thread.
pub struct Output(bool);

impl Output {
    pub fn new() -> Self {
        Self(unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() })
    }

    // A permit holds the runtime lock only across the final check and Windows
    // submission. Never keep one while querying devices or waiting for a player.
    pub fn send<G>(
        &mut self,
        command: Command,
        target: Destination,
        permit: impl Fn() -> Option<G>,
    ) -> Result<()> {
        if permit().is_none() {
            return Err(CANCELLED);
        }
        match command {
            Command::Shortcut(chord) => {
                if target.generation == 0 {
                    return Err("Window tracking unavailable. Restart Gliscor before using shortcuts.");
                }
                if target.process == std::process::id() {
                    return Err("Switch to the app that should receive the shortcut.");
                }
                send_chord(
                    chord,
                    |vk| unsafe { GetAsyncKeyState(i32::from(vk)) < 0 },
                    permit,
                    |keys| send_keys(keys, target),
                )
            }
            _ if !self.0 => Err("Windows media controls are unavailable."),
            Command::Mute => toggle_mute(permit),
            _ => playback(command, permit),
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if self.0 {
            unsafe { RoUninitialize() }
        }
    }
}

fn toggle_mute<G>(permit: impl Fn() -> Option<G>) -> Result<()> {
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).map_err(|_| AUDIO)?;
        let endpoint: IAudioEndpointVolume = devices
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .and_then(|d| d.Activate(CLSCTX_ALL, None))
            .map_err(|_| AUDIO)?;
        let muted = endpoint.GetMute().map_err(|_| AUDIO)?.as_bool();
        let _guard = permit().ok_or(CANCELLED)?;
        endpoint.SetMute(!muted, std::ptr::null()).map_err(|_| AUDIO)
    }
}

fn wait_for_completion(ready: mpsc::Receiver<()>, timeout: Duration, cancel: impl FnOnce()) -> Result<()> {
    if ready.recv_timeout(timeout).is_ok() {
        return Ok(());
    }
    cancel();
    Err(TIMED_OUT)
}

// A pending WinRT operation must not monopolize the worker. A late completion
// can only signal its own dropped receiver. Never retry an accepted command.
fn player_result<T: windows_core::RuntimeType + 'static>(
    request: windows_core::Result<IAsyncOperation<T>>,
    failure: &'static str,
) -> Result<T> {
    let op = request.map_err(|_| failure)?;
    let (done, ready) = mpsc::channel();
    let handler = AsyncOperationCompletedHandler::<T>::new(move |_, _| {
        let _ = done.send(());
        Ok(())
    });
    if op.SetCompleted(&handler).is_err() {
        let _ = op.Cancel();
        return Err(failure);
    }
    wait_for_completion(ready, Duration::from_millis(500), || {
        let _ = op.Cancel();
    })?;
    op.GetResults().map_err(|_| failure)
}

#[derive(Debug, PartialEq, Eq)]
enum PlaybackAction {
    Play,
    Pause,
    Toggle,
}

// Some Windows players publish only the state-specific actions. Pick one
// request up front. Retrying a rejected or late toggle could undo a pause.
fn playback_action(
    status: Option<Status>,
    can_play: bool,
    can_pause: bool,
    can_toggle: bool,
) -> Result<PlaybackAction> {
    match status {
        Some(Status::Playing) if can_pause => Ok(PlaybackAction::Pause),
        Some(Status::Paused | Status::Stopped) if can_play => Ok(PlaybackAction::Play),
        _ if can_toggle => Ok(PlaybackAction::Toggle),
        _ => Err(UNSUPPORTED),
    }
}

fn playback<G>(command: Command, permit: impl Fn() -> Option<G>) -> Result<()> {
    let sessions = player_result(Sessions::RequestAsync(), PLAYER)?;
    if permit().is_none() {
        return Err(CANCELLED);
    }
    let session = sessions.GetCurrentSession().map_err(|_| PLAYER)?;
    let info = session.GetPlaybackInfo().map_err(|_| PLAYER)?;
    let controls = info.Controls().map_err(|_| UNSUPPORTED)?;
    let check = || {
        if sessions.GetCurrentSession().ok().as_ref() != Some(&session) {
            return Err(CANCELLED);
        }
        permit().ok_or(CANCELLED)
    };
    let request = match command {
        Command::Next if controls.IsNextEnabled().unwrap_or(false) => {
            let _guard = check()?;
            session.TrySkipNextAsync()
        }
        Command::Previous if controls.IsPreviousEnabled().unwrap_or(false) => {
            let _guard = check()?;
            session.TrySkipPreviousAsync()
        }
        Command::PlayPause => {
            let action = playback_action(
                info.PlaybackStatus().ok(),
                controls.IsPlayEnabled().unwrap_or(false),
                controls.IsPauseEnabled().unwrap_or(false),
                controls.IsPlayPauseToggleEnabled().unwrap_or(false),
            )?;
            let _guard = check()?;
            match action {
                PlaybackAction::Pause => session.TryPauseAsync(),
                PlaybackAction::Play => session.TryPlayAsync(),
                PlaybackAction::Toggle => session.TryTogglePlayPauseAsync(),
            }
        }
        Command::SeekBack | Command::SeekForward if controls.IsPlaybackPositionEnabled().unwrap_or(false) => {
            let timeline = session.GetTimelineProperties().map_err(|_| UNSUPPORTED)?;
            let min = timeline.MinSeekTime().map_err(|_| UNSUPPORTED)?.Duration;
            let max = timeline.MaxSeekTime().map_err(|_| UNSUPPORTED)?.Duration;
            let position = timeline.Position().map_err(|_| UNSUPPORTED)?.Duration;
            // The timeline position is a sample at LastUpdatedTime, not a running clock.
            let elapsed = if info.PlaybackStatus().map_err(|_| UNSUPPORTED)? == Status::Playing {
                let updated = timeline.LastUpdatedTime().map_err(|_| UNSUPPORTED)?.UniversalTime;
                let ticks = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| UNSUPPORTED)?
                    .as_nanos()
                    / 100;
                let now = ticks as i64 + 116_444_736_000_000_000;
                let rate = info.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.0);
                if updated <= 0 || !rate.is_finite() {
                    return Err(UNSUPPORTED);
                }
                (now.saturating_sub(updated).max(0) as f64 * rate) as i64
            } else {
                0
            };
            let target =
                seek_target(position.saturating_add(elapsed), min, max, command == Command::SeekForward)?;
            let _guard = check()?;
            session.TryChangePlaybackPositionAsync(target)
        }
        _ => return Err(UNSUPPORTED),
    };
    if player_result(request, REJECTED)? {
        Ok(())
    } else {
        Err(REJECTED)
    }
}

fn seek_target(position: i64, min: i64, max: i64, forward: bool) -> Result<i64> {
    if min >= max {
        return Err(UNSUPPORTED);
    }
    const TEN_SECONDS: i64 = 100_000_000; // Windows uses 100 ns units.
    let start = position.clamp(min, max);
    let target = start.saturating_add(if forward { TEN_SECONDS } else { -TEN_SECONDS }).clamp(min, max);
    if start == target {
        return Err("Already at the seek limit.");
    }
    Ok(target)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    code: u8,
    up: bool,
}

fn send_keys(keys: &[Key], target: Destination) -> usize {
    let inputs: Vec<_> = keys
        .iter()
        .map(|key| {
            let mut flags = KEYBD_EVENT_FLAGS(0);
            if key.up {
                flags |= KEYEVENTF_KEYUP;
            }
            if (0x25..=0x28).contains(&key.code) {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(u16::from(key.code)),
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            }
        })
        .collect();
    // Recheck after building the batch. Always allow cleanup of a partial send.
    if keys.first().is_some_and(|key| !key.up) && foreground() != Some(target) {
        return 0;
    }
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) as usize }
}

fn send_chord<G>(
    chord: Shortcut,
    held: impl Fn(u8) -> bool,
    permit: impl Fn() -> Option<G>,
    mut send: impl FnMut(&[Key]) -> usize,
) -> Result<()> {
    if !chord.valid() {
        return Err("Unsupported shortcut.");
    }
    if [0x10, 0x11, 0x12, 0x5b, 0x5c, chord.key].into_iter().any(held) {
        return Err("Release held keys before using the shortcut.");
    }
    let mut keys = vec![if chord.ctrl { 0x11 } else { 0x12 }];
    if chord.shift {
        keys.push(0x10);
    }
    keys.push(chord.key);
    let mut events: Vec<_> = keys.iter().map(|&code| Key { code, up: false }).collect();
    events.extend(keys.iter().rev().map(|&code| Key { code, up: true }));
    // A single batch keeps the presses and releases contiguous. On a partial
    // insert, send only the outstanding releases, even if focus changed.
    let sent = {
        let _guard = permit().ok_or(CANCELLED)?;
        send(&events)
    };
    if sent == events.len() {
        return Ok(());
    }
    let outstanding = sent.min(events.len().saturating_sub(sent));
    let mut stuck = false;
    for release in &events[events.len() - outstanding..] {
        let key = std::slice::from_ref(release);
        if send(key) == 0 && send(key) == 0 {
            stuck = true;
        }
    }
    if stuck {
        return Err("Windows blocked a key release. Press and release the shortcut keys.");
    }
    Err("Windows blocked all or part of the shortcut.")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHORD: Shortcut = Shortcut { ctrl: true, alt: false, shift: true, key: b'K' };

    #[test]
    fn playing_and_paused_sessions_can_expose_separate_commands() {
        use PlaybackAction::*;
        for toggle in [false, true] {
            assert_eq!(playback_action(Some(Status::Playing), false, true, toggle), Ok(Pause));
            for state in [Status::Paused, Status::Stopped] {
                assert_eq!(playback_action(Some(state), true, false, toggle), Ok(Play));
            }
        }
    }

    #[test]
    fn unknown_or_inconsistent_player_state_never_guesses_or_sends_stop() {
        use PlaybackAction::Toggle;
        for state in [None, Some(Status::Changing), Some(Status::Playing), Some(Status::Paused)] {
            assert_eq!(playback_action(state, false, false, true), Ok(Toggle));
            assert_eq!(playback_action(state, false, false, false), Err(UNSUPPORTED));
        }
        assert_eq!(playback_action(None, true, true, false), Err(UNSUPPORTED));
        assert_eq!(playback_action(Some(Status::Playing), true, false, false), Err(UNSUPPORTED));
        assert_eq!(playback_action(Some(Status::Paused), false, true, false), Err(UNSUPPORTED));
    }

    #[test]
    fn missing_window_tracking_refuses_shortcuts_before_reading_keys() {
        let target = Destination { window: 1, process: std::process::id(), generation: 0 };
        let mut output = Output(false);
        assert_eq!(
            output.send(Command::Shortcut(CHORD), target, || Some(())),
            Err("Window tracking unavailable. Restart Gliscor before using shortcuts.")
        );
    }

    #[test]
    fn stalled_player_is_cancelled_and_a_late_callback_cannot_complete_the_next_request() {
        let (late, pending) = mpsc::channel();
        let mut cancelled = false;
        assert_eq!(wait_for_completion(pending, Duration::ZERO, || cancelled = true), Err(TIMED_OUT));
        assert!(cancelled);
        let (done, next) = mpsc::channel();
        assert!(late.send(()).is_err());
        assert_eq!(next.try_recv(), Err(mpsc::TryRecvError::Empty));
        done.send(()).unwrap();
        assert_eq!(wait_for_completion(next, Duration::ZERO, || panic!("already complete")), Ok(()));
    }

    #[test]
    fn partial_batches_release_exactly_the_keys_that_were_pressed() {
        for prefix in 0..=6 {
            let mut heard = vec![];
            let result = send_chord(
                CHORD,
                |_| false,
                || Some(()),
                |keys| {
                    let sent = if keys.len() > 1 { prefix } else { 1 };
                    heard.extend_from_slice(&keys[..sent]);
                    sent
                },
            );
            assert_eq!(result.is_ok(), prefix == 6);
            let down = &[0x11, 0x10, b'K'][..prefix.min(3)];
            let expected: Vec<_> = down
                .iter()
                .map(|&code| Key { code, up: false })
                .chain(down.iter().rev().map(|&code| Key { code, up: true }))
                .collect();
            assert_eq!(heard, expected, "prefix {prefix}");
        }
    }

    #[test]
    fn blocked_release_does_not_skip_remaining_modifiers() {
        let mut releases = vec![];
        let result = send_chord(
            CHORD,
            |_| false,
            || Some(()),
            |keys| {
                if keys.len() > 1 {
                    return 3;
                }
                assert!(keys[0].up);
                releases.push(keys[0].code);
                usize::from(keys[0].code != b'K')
            },
        );
        assert!(result.unwrap_err().contains("release"));
        assert_eq!(releases, [b'K', b'K', 0x10, 0x11]);
    }

    #[test]
    fn held_keys_invalid_bindings_and_focus_loss_emit_nothing() {
        for held in [0x10, 0x11, 0x12, 0x5b, 0x5c, b'K'] {
            assert!(send_chord(CHORD, |key| key == held, || Some(()), |_| panic!()).is_err());
        }
        let invalid = Shortcut { key: 0, ..CHORD };
        assert!(send_chord(invalid, |_| false, || Some(()), |_| panic!()).is_err());
        assert_eq!(send_chord(CHORD, |_| false, || None::<()>, |_| panic!()), Err(CANCELLED));
    }

    #[test]
    fn cancellation_cannot_run_between_authorization_and_shortcut_submission() {
        let lock = std::sync::Mutex::new(());
        let sent = send_chord(
            CHORD,
            |_| false,
            || lock.try_lock().ok(),
            |keys| {
                assert!(lock.try_lock().is_err());
                keys.len()
            },
        );
        assert!(sent.is_ok());
        assert!(lock.try_lock().is_ok());
    }

    #[test]
    fn seek_uses_ten_seconds_and_respects_the_players_limits() {
        const SECOND: i64 = 10_000_000;
        let seek = |position, forward| seek_target(position * SECOND, 5 * SECOND, 30 * SECOND, forward);
        assert_eq!(seek(12, true), Ok(22 * SECOND));
        assert_eq!(seek(12, false), Ok(5 * SECOND));
        assert_eq!(seek(24, true), Ok(30 * SECOND));
        assert!(seek(30, true).is_err());
        assert!(seek(5, false).is_err());
        assert_eq!(seek_target(0, 0, 0, true), Err(UNSUPPORTED));
    }
}
