use super::*;
use crate::gesture::{self, zones::Zones, Edge};

#[test]
fn desktop_save_protects_both_slint_shortcuts_and_preserves_the_draft() {
    use crate::config::{
        self,
        background::{Kind, Mode},
    };
    use gesture::zones::{Binding, Shortcut};
    use std::fs;

    let base = std::env::temp_dir().join(format!("gliscor-shared-shortcuts-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    fs::create_dir(base.join("slint")).unwrap();
    let pref = base.join("slint/background.txt");
    let path = base.join("settings.json");
    let file = Config::new(path.clone());
    let program = config::sign_in_program().unwrap();
    let state = Shared::default();
    let initial = Settings::default();
    file.lock.lock().unwrap().enabled = Some(initial.startup);
    file.save(initial, false, false).unwrap();
    let original = fs::read(&path).unwrap();
    let custom = Mode {
        kind: Kind::Keys,
        pair: [
            Shortcut { ctrl: true, alt: false, shift: false, key: b'H' },
            Shortcut { ctrl: false, alt: true, shift: true, key: b'7' },
        ],
    };
    let encoded = serde_json::to_string(&custom).unwrap();
    for (text, pair) in [("zp", Mode::default().pair), (encoded.as_str(), custom.pair)] {
        fs::write(&pref, text).unwrap();
        for shortcut in pair {
            let binding = Binding::Shortcut { shortcut };
            for (top, bottom) in [(binding, Binding::default()), (Binding::default(), binding)] {
                let zones = Zones { top, bottom, ..Zones::default() };
                let draft = Settings { zones, ..initial };
                state.lock().unwrap().preview_settings(Some(draft)).unwrap();
                let result = save_settings(draft, false, &program, &state, &file);
                assert!(matches!(result, Err(message) if message.contains("Slint background")));
                let guard = state.lock().unwrap();
                assert_eq!(guard.view.settings, initial);
                assert_eq!(guard.view.preview, Some(draft));
                assert_eq!(fs::read(&path).unwrap(), original);
                assert_eq!(fs::read_to_string(&pref).unwrap(), text);
            }
        }
    }
    // The same assignment becomes available immediately when keys are disabled.
    let draft = state.lock().unwrap().view.preview.unwrap();
    fs::write(&pref, "tray").unwrap();
    save_settings(draft, false, &program, &state, &file).unwrap();
    assert_eq!(file.load(), Some((draft, false)));
    assert_eq!(fs::read_to_string(&pref).unwrap(), "tray");
    fs::remove_file(path).unwrap();
    fs::remove_file(pref).unwrap();
    fs::remove_dir(base.join("slint")).unwrap();
    fs::remove_dir(base).unwrap();
}

#[test]
fn live_receipt_and_tray_pause_are_ordered_even_when_the_mode_switches_back() {
    let state = Shared::default();
    let initial = state.lock().unwrap().view.preview_epoch;
    let live = change_mode(&state, true, |_, _| Ok(())).unwrap();
    let paused = change_mode(&state, false, |_, _| Ok(())).unwrap();
    assert!(live.live && !paused.live);
    assert!(initial < live.preview_epoch && live.preview_epoch < paused.preview_epoch);
}

#[test]
fn zone_preview_blocks_live_and_survives_tray_pause_retries() {
    let state = Shared::default();
    let settings = Settings { remember_live: true, ..Settings::default() };
    {
        let mut guard = state.lock().unwrap();
        guard.configure(settings, false);
        let epoch = guard.view.preview_epoch;
        let options =
            Zones { top: gesture::zones::Binding::Level(gesture::Action::Volume), ..Zones::default() };
        guard.request_zones(Some(options), epoch, 1000, 0, true).unwrap();
    }
    assert!(change_mode(&state, true, |_, _| panic!("must stay in Preview")).is_err());
    assert!(change_mode(&state, false, |_, _| Err("read only".into())).is_err());
    let mut written = None;
    let view = change_mode(&state, false, |saved, live| {
        written = Some((saved, live));
        Ok(())
    })
    .unwrap();
    assert_eq!(written, Some((settings, false)));
    assert!(!view.live && view.error.is_none());
    assert_eq!(view.zones.unwrap().options.top, gesture::zones::Binding::Level(gesture::Action::Volume));
}

#[test]
fn tray_pause_retries_the_saved_mode_without_discarding_calibration() {
    let state = Shared::default();
    let saved = Settings { remember_live: true, ..Settings::default() };
    state.lock().unwrap().configure(saved, true);
    assert!(change_mode(&state, false, |_, _| Err("read only".into())).is_err());
    let draft = Settings { typing_ms: 500, ..saved };
    {
        let mut guard = state.lock().unwrap();
        assert!(!guard.view.live);
        guard.preview_settings(Some(draft)).unwrap();
        let epoch = guard.view.preview_epoch;
        guard.request_calibration(Some(Edge::Left), epoch, 1000, 0, true).unwrap();
    }
    assert!(change_mode(&state, true, |_, _| panic!("must stay in Preview")).is_err());
    assert!(change_mode(&state, false, |_, _| Err("still read only".into())).is_err());
    let mut written = None;
    let view = change_mode(&state, false, |settings, live| {
        written = Some((settings, live));
        Ok(())
    })
    .unwrap();
    assert_eq!(written, Some((saved, false)));
    assert!(!view.live && view.error.is_none());
    assert_eq!(view.preview, Some(draft));
    assert_eq!(view.calibration.unwrap().side, Edge::Left);
}
