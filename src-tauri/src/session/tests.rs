use super::*;
use crate::gesture::{self, zones::Zones, Edge};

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
