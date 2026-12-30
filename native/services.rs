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
