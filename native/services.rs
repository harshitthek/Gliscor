//! Exercise the Slint controller and real Windows queues without device writes.
use crate::editor::Editing;
use crate::gesture::{
    zones::{Command, Shortcut},
    Frame, Touch,
};
use crate::lifecycle::Event;
use crate::output::commands::Destination;
use crate::{config, load_from};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

const PLAYER: Destination = Destination { window: 11, process: 22, generation: 1 };

fn stored(base: &Path) -> Editing {
    // Use the startup state supplied by Windows without touching the registry.
    let mut e = load_from(base, config::sign_in_program().unwrap(), Some(false));
    e.focus(true);
    e
}

fn swipe(e: &Editing, now: Instant) {
    let mut rt = e.state.lock().unwrap();
    let epoch = rt.signals.epoch();
    for x in [0.30, 0.50, 0.80] {
        let frame = Frame { touches: vec![Touch { id: 1, x, y: 0.05 }], blocked: false };
        rt.receive_touchpad(7, Some(frame), epoch, 0, 0, now);
    }
    rt.receive_touchpad(7, Some(Frame::default()), epoch, 0, 0, now);
}

#[test]
fn saved_zone_reaches_the_player_once_and_a_later_success_clears_rejection() {
    let base = std::env::temp_dir().join(format!("gliscor-player-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let mut e = stored(&base);
    let now = Instant::now();
    e.act("zones", 0).unwrap();
    e.act("binding", 4).unwrap();
    swipe(&e, now);
    let preview = e.snapshot().zones.unwrap().media.unwrap();
    assert_eq!((preview.command, preview.count), (Command::PlayPause, 1));
    assert!(e.state.lock().unwrap().deliver_for_test(PLAYER, now, Ok(())).is_none());
    e.act("keep", 0).unwrap();
    e.act("mode", 1).unwrap();
    assert!(!e.snapshot().live);
    assert!(!base.join("settings.json").exists());
    e.act("settings", 0).unwrap();
    e.act("remember", 0).unwrap();
    e.act("apply", 0).unwrap();
    e.act("mode", 1).unwrap();

    let uncertain = load_from(&base, config::sign_in_program().unwrap(), None);
    assert!(!uncertain.snapshot().live);
    assert!(uncertain.snapshot().error.is_some());
    let mut e = stored(&base);
    assert!(e.snapshot().live);
    e.state.lock().unwrap().foreground(Some(PLAYER));
    for result in [Err("Player rejected pause"), Ok(())] {
        swipe(&e, now);
        let mut rt = e.state.lock().unwrap();
        assert_eq!(rt.deliver_for_test(PLAYER, now, result), Some(Command::PlayPause));
        assert!(rt.deliver_for_test(PLAYER, now, Ok(())).is_none());
        assert_eq!(rt.view.command_error, result.err());
    }

    swipe(&e, now);
    e.act("pause", 0).unwrap();
    assert!(!stored(&base).snapshot().live);
    assert!(e.state.lock().unwrap().deliver_for_test(PLAYER, now, Ok(())).is_none());
    fs::remove_file(base.join("settings.json")).unwrap();
    fs::remove_dir(base).unwrap();
}

#[test]
fn recovery_requires_confirmation_and_preserves_the_original_file() {
    let base = std::env::temp_dir().join(format!("gliscor-recover-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let path = base.join("settings.json");
    let backup = path.with_extension("json.backup");
    fs::write(&path, b"{").unwrap();
    let mut e = stored(&base);
    assert!(e.snapshot().recovery);
    e.act("mode", 1).unwrap();
    assert!(!e.snapshot().live);
    assert!(e.act("apply", 0).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"{");
    assert!(!backup.exists());
    e.act("settings", 0).unwrap();
    e.act("apply", 0).unwrap();
    assert!(!e.snapshot().recovery);
    assert!(!stored(&base).snapshot().recovery);
    assert_eq!(fs::read(&backup).unwrap(), b"{");
    fs::remove_file(backup).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(base).unwrap();
}

#[test]
fn reconnect_refreshes_live_levels_and_pausing_rejects_late_samples() {
    let mut e = Editing::default();
    e.act("mode", 1).unwrap();
    let now = Instant::now();
    {
        let mut rt = e.state.lock().unwrap();
        assert!(rt.view.reading);
        rt.sample_for_test(Some((0, true)), Some(0));
        assert_eq!((rt.view.volume, rt.view.brightness), (Some(0), Some(0)));
        assert!(rt.view.muted && !rt.view.reading);
        rt.signals.notify(Event::Disconnect);
        rt.poll(now);
        rt.sample_for_test(Some((45, true)), Some(70));
        assert_eq!((rt.view.volume, rt.view.brightness), (None, None));
        assert!(!rt.view.muted && !rt.view.reading);
        rt.signals.notify(Event::Connect);
        rt.poll(now);
        assert!(rt.view.reading);
        rt.sample_for_test(Some((45, false)), Some(70));
    }
    let v = e.snapshot();
    assert_eq!((v.volume, v.brightness), (Some(45), Some(70)));
    e.focus(true);
    assert!(e.snapshot().reading);
    e.act("pause", 0).unwrap();
    e.state.lock().unwrap().sample_for_test(Some((12, true)), Some(99));
    let v = e.snapshot();
    assert_eq!((v.volume, v.brightness), (Some(50), Some(50)));
    assert!(!v.live && !v.reading && !v.muted);
}

#[test]
fn failed_save_preserves_cursor_rules_and_retry_activates_only_the_selected_side() {
    let base = std::env::temp_dir().join(format!("gliscor-hold-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let path = base.join("settings.json");
    let mut e = stored(&base);
    e.act("settings", 0).unwrap();
    e.act("hold", 0).unwrap();
    e.act("r-hold", 0).unwrap();
    e.act("l-distance", 0).unwrap();
    e.act("l-delay", 25).unwrap();
    let draft = e.pending.unwrap();
    // A directory in place of the file prevents a write on every Windows runner.
    fs::create_dir(&path).unwrap();
    assert!(e.act("apply", 0).is_err());
    assert_eq!(e.pending, Some(draft));
    assert!(!e.snapshot().settings.hold);
    fs::remove_dir(&path).unwrap();
    e.act("apply", 0).unwrap();

    let mut e = stored(&base);
    assert_eq!(e.snapshot().settings, draft);
    e.act("mode", 1).unwrap();
    {
        let mut rt = e.state.lock().unwrap();
        let now = Instant::now();
        let contact = |x| Frame { touches: vec![Touch { id: 1, x, y: 0.5 }], blocked: false };
        rt.pointer_state(true, true);
        rt.receive(Ok(contact(0.95)), now);
        assert!(!rt.pointer_candidate());
        rt.receive(Ok(Frame::default()), now);
        rt.receive(Ok(contact(0.05)), now);
        assert!(!rt.holding(now + Duration::from_millis(24)));
        assert!(rt.holding(now + Duration::from_millis(25)));
        rt.pointer_state(false, true);
        rt.pointer_state(true, true);
        assert!(!rt.holding(now + Duration::from_millis(26)));
    }
    e.act("pause", 0).unwrap();
    e.act("reset-hold", 0).unwrap();
    assert!(e.pending.unwrap().cursor.is_default());
    assert_eq!(stored(&base).snapshot().settings, draft);
    fs::remove_file(path).unwrap();
    fs::remove_dir(base).unwrap();
}

#[test]
fn focus_loss_discards_the_queued_shortcut_without_changing_the_saved_chord() {
    let mut e = Editing { focused: true, ..Default::default() };
    for (name, value) in [
        ("zones", 0),
        ("binding", 7),
        ("key", 11),
        ("shift", 0),
        ("confirm-key", 0),
        ("keep", 0),
        ("apply", 0),
        ("mode", 1),
    ] {
        e.act(name, value).unwrap();
    }
    let now = Instant::now();
    e.state.lock().unwrap().foreground(Some(PLAYER));
    swipe(&e, now);
    e.focus(false);
    e.focus(true);
    assert!(e.state.lock().unwrap().deliver_for_test(PLAYER, now, Ok(())).is_none());
    swipe(&e, now);
    let chord = Shortcut { ctrl: true, alt: false, shift: true, key: b'K' };
    let mut rt = e.state.lock().unwrap();
    assert_eq!(rt.deliver_for_test(PLAYER, now, Ok(())), Some(Command::Shortcut(chord)));
    assert!(rt.deliver_for_test(PLAYER, now, Ok(())).is_none());
}

#[test]
fn tray_resume_requires_a_successful_pause_from_live() {
    use crate::background::{Kind, Mode};
    let mut e = Editing { background: Mode::default().with_kind(Kind::Tray), ..Editing::default() };
    e.tray_pause().unwrap();
    assert!(!e.snapshot().live && !e.resumable);
    e.act("mode", 1).unwrap();
    e.tray_pause().unwrap();
    assert!(!e.snapshot().live && e.resumable);
    e.act("width", 18).unwrap();
    assert!(!e.can_unload());
    assert!(e.tray_pause().is_err());
    assert_eq!(e.pending.unwrap().left.width, 18);
    e.act("discard", 0).unwrap();
    e.tray_pause().unwrap();
    assert!(e.snapshot().live && !e.resumable);
    e.tray_pause().unwrap();
    e.act("mode", 1).unwrap();
    e.act("mode", 0).unwrap();
    e.tray_pause().unwrap();
    assert!(!e.snapshot().live && !e.resumable);
    e.background = Mode::default();
    e.act("mode", 1).unwrap();
    e.tray_pause().unwrap();
    e.tray_pause().unwrap();
    assert!(!e.snapshot().live && !e.resumable);
}

#[test]
fn failed_remembered_resume_can_retry_without_enabling_live_early() {
    use crate::background::{Kind, Mode};
    let dir = std::env::temp_dir().join(format!("gliscor-resume-{}", std::process::id()));
    let mut e = stored(&dir);
    e.background = Mode::default().with_kind(Kind::Tray);
    e.act("remember", 0).unwrap();
    e.act("apply", 0).unwrap();
    e.act("mode", 1).unwrap();
    e.tray_pause().unwrap();
    let file = dir.join("settings.json");
    let saved = fs::read(&file).unwrap();
    fs::write(&file, b"{").unwrap();
    assert!(e.tray_pause().unwrap_err().contains("Could not save the startup mode"));
    assert!(e.resumable && !e.snapshot().live);
    assert_eq!(fs::read(&file).unwrap(), b"{");
    fs::write(&file, saved).unwrap();
    e.tray_pause().unwrap();
    assert!(!e.resumable && e.snapshot().live);
    assert!(stored(&dir).snapshot().live);
    let live = fs::read(&file).unwrap();
    fs::write(&file, b"{").unwrap();
    assert!(e.tray_pause().unwrap_err().contains("Could not save the startup mode"));
    assert!(!e.resumable && !e.snapshot().live);
    fs::write(&file, live).unwrap();
    e.tray_pause().unwrap();
    assert!(!e.resumable && !e.snapshot().live);
    assert!(!stored(&dir).snapshot().live);
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn failed_pause_retries_preview_without_resuming_or_losing_edits() {
    use crate::background::{Kind, Mode};
    let dir = std::env::temp_dir().join(format!("gliscor-pause-retry-{}", std::process::id()));
    let mut e = stored(&dir);
    e.background = Mode::default().with_kind(Kind::Keys);
    e.act("remember", 0).unwrap();
    e.act("apply", 0).unwrap();
    let file = dir.join("settings.json");
    // Block the temporary write while leaving the previous Live file readable.
    let staging = file.with_extension(format!("{}.tmp", std::process::id()));
    for from_tray in [true, false] {
        e.act("mode", 1).unwrap();
        e.act("width", 18).unwrap();
        fs::create_dir(&staging).unwrap();
        assert!(e.tray_pause().is_err());
        assert!(e.retry_pause && !e.resumable && !e.snapshot().live);
        assert!(stored(&dir).snapshot().live);
        assert!(e.tray_pause().is_err());
        assert!(!e.snapshot().live);
        fs::remove_dir(&staging).unwrap();
        if from_tray {
            e.tray_pause().unwrap();
        } else {
            e.act("mode", 0).unwrap();
        }
        assert!(!e.retry_pause && !e.resumable && !e.snapshot().live);
        assert!(!stored(&dir).snapshot().live);
        assert_eq!(e.pending.unwrap().left.width, 18);
        e.act("discard", 0).unwrap();
        // An ordinary click on the selected Preview tab needs no disk write.
        fs::create_dir(&staging).unwrap();
        e.act("mode", 0).unwrap();
        fs::remove_dir(&staging).unwrap();
    }
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn choosing_preview_clears_the_keyboard_resume_action() {
    use crate::background::{Kind, Mode};
    let mut e = Editing { background: Mode::default().with_kind(Kind::Tray), ..Editing::default() };
    e.act("mode", 1).unwrap();
    e.tray_pause().unwrap();
    assert!(e.resumable);
    e.act("mode", 0).unwrap();
    e.tray_pause().unwrap();
    assert!(!e.resumable && !e.snapshot().live);
}

#[test]
fn a_guide_or_an_open_editor_keeps_its_window() {
    for name in ["calibrate", "zones", "settings", "help"] {
        let mut e = Editing { focused: true, ..Editing::default() };
        assert!(e.can_unload());
        e.act(name, 0).unwrap();
        assert!(!e.can_unload(), "{name}");
        e.act("cancel", 0).unwrap();
        assert!(e.can_unload(), "{name}");
    }
}

#[test]
fn pausing_and_sleep_cannot_rearm_a_held_contact() {
    use crate::background::{Kind, Mode};
    let mut e = Editing { background: Mode::default().with_kind(Kind::Tray), ..Editing::default() };
    e.act("mode", 1).unwrap();
    let now = Instant::now();
    let touch = |y| Frame { touches: vec![Touch { id: 1, x: 0.02, y }], blocked: false };
    {
        let mut rt = e.state.lock().unwrap();
        assert!(!rt.receive(Ok(touch(0.75)), now));
        assert!(rt.receive(Ok(touch(0.65)), now));
    }
    e.tray_pause().unwrap();
    let signals = e.state.lock().unwrap().signals.clone();
    signals.notify(Event::Suspend);
    assert!(e.tray_pause().is_err());
    assert!(!e.snapshot().live);
    signals.notify(Event::Resume);
    assert!(!e.snapshot().live);
    e.tray_pause().unwrap();
    let mut rt = e.state.lock().unwrap();
    assert!(!rt.receive(Ok(touch(0.25)), now));
    rt.receive(Ok(Frame::default()), now);
    assert!(!rt.receive(Ok(touch(0.75)), now));
    assert!(rt.receive(Ok(touch(0.65)), now));
}

#[test]
fn conflicting_gesture_cannot_be_applied_over_registered_shortcuts() {
    use crate::background::{Kind, Mode};
    let background = Mode::default().with_kind(Kind::Keys);
    let mut e = Editing { background, focused: true, ..Editing::default() };
    for (action, value) in
        [("zones", 0), ("binding", 7), ("key", 26), ("shift", 0), ("confirm-key", 0), ("keep", 0)]
    {
        e.act(action, value).unwrap();
    }
    assert!(e.act("apply", 0).unwrap_err().contains("Ctrl + Shift + Z"));
    assert!(e.snapshot().settings.zones.is_empty());
    assert!(e.pending.is_some());
    e.background = Mode::from_choices((1, 7), (1, 18)).unwrap();
    e.act("apply", 0).unwrap();
    assert!(!e.snapshot().settings.zones.is_empty());
}
