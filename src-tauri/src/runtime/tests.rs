use super::*;
use crate::gesture::zones::{Binding, Command, CornerKind, Media, MediaPreview};
use crate::lifecycle::Event;

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn touch(x: f32, y: f32) -> Frame {
    Frame { touches: vec![Touch { id: 3, x, y }], blocked: false }
}

#[test]
fn zone_edits_require_lift_and_keep_the_edge_draft_without_dispatching() {
    let mut state = Runtime::default();
    let now = Instant::now();
    let mut draft = Settings::default();
    draft.right.width = 22;
    draft.right.reverse = true;
    state.preview_settings(Some(draft)).unwrap();
    let mut options =
        Zones { top: Binding::Level(Action::Volume), lower_right: Action::Volume, ..Zones::default() };
    state.request_zones(Some(options), 0, 1000, 0, true).unwrap();
    assert!(state.preview_settings(None).is_err());
    assert!(state.calibrate(Some(Edge::Left)).is_err());
    for x in [0.25, 0.41] {
        assert!(!state.receive(Ok(touch(x, 0.03)), now));
    }
    assert_eq!(state.view.volume, Some(60));
    options.top = Binding::Level(Action::Brightness);
    state.request_zones(Some(options), 1, 1000, 1, true).unwrap();
    assert!(state.view.zones.as_ref().unwrap().active.is_none());
    for frame in [touch(0.44, 0.03), touch(0.63, 0.03), Frame::default()] {
        assert!(!state.receive(Ok(frame), now));
    }
    assert_eq!(state.view.brightness, Some(50));
    for y in [0.60, 0.44] {
        assert!(!state.receive(Ok(touch(0.78, y)), now));
    }
    assert_eq!(state.view.volume, Some(50));
    state.request_zones(None, 2, 1000, 2, true).unwrap();
    for frame in [touch(0.78, 0.4), touch(0.78, 0.6), Frame::default()] {
        assert!(!state.receive(Ok(frame), now));
    }
    assert_eq!(state.view.brightness, Some(50));
    assert_eq!(state.view.preview, Some(draft));
    assert_eq!(state.view.settings, Settings::default());
    assert!(state.delivery.next(now).is_none());
    assert!(state.indicator(now).is_none());
    assert!(!state.view.in_guide());
}

#[test]
fn reloading_settings_discards_the_zone_map_and_restores_two_vertical_sides() {
    let mut state = Runtime::default();
    let now = Instant::now();
    let saved = Settings::default();
    let options = Zones {
        top: Binding::Level(Action::Volume),
        bottom: Binding::Level(Action::Brightness),
        lower_left: Action::Brightness,
        lower_right: Action::Volume,
        corners: true,
    };
    state.request_zones(Some(options), 0, 1000, 0, true).unwrap();
    let old_epoch = state.view.preview_epoch;
    let encoded = serde_json::to_string(&state.view.settings).unwrap();
    assert_eq!(encoded, serde_json::to_string(&saved).unwrap());
    state.configure(serde_json::from_str(&encoded).unwrap(), false);
    assert!(state.view.zones.is_none());
    assert!(state.request_zones(Some(options), old_epoch, 1000, 0, true).is_err());
    for y in [0.04, 0.96] {
        for frame in [touch(0.3, y), touch(0.62, y), Frame::default()] {
            assert!(!state.receive(Ok(frame), now));
        }
    }
    assert_eq!((state.view.volume, state.view.brightness), (Some(50), Some(50)));
    for x in [0.04, 0.96] {
        for frame in [touch(x, 0.96), touch(x, 0.80), Frame::default()] {
            assert!(!state.receive(Ok(frame), now));
        }
        assert_eq!(state.view.volume, Some(60));
    }
    assert_eq!(state.view.brightness, Some(60));
    assert!(state.delivery.next(now).is_none());
}

#[test]
fn zones_reject_stale_unfocused_calibrating_and_live_requests() {
    let mut state = Runtime::default();
    let zones = Some(Zones { bottom: Binding::Level(Action::Brightness), ..Zones::default() });
    assert!(state.request_zones(zones, 0, 1000, 1000, true).is_err());
    assert!(state.request_zones(zones, 0, 1000, 1, false).is_err());
    state.calibrate(Some(Edge::Left)).unwrap();
    assert!(state.request_zones(zones, 1, 1000, 2, true).is_err());
    assert!(state.view.calibration.is_some());
    state.calibrate(None).unwrap();
    state.request_zones(zones, 2, 1000, 3, true).unwrap();
    let now = Instant::now();
    state.receive(Ok(touch(0.32, 0.96)), now);
    state.lost_focus();
    assert!(state.request_zones(zones, 3, 1000, 4, true).is_err());
    assert!(!state.view.in_guide());
    state.receive(Ok(touch(0.68, 0.96)), now);
    assert_eq!(state.view.brightness, Some(50));
    state.configure(Settings::default(), true);
    assert!(state.request_zones(zones, state.view.preview_epoch, 1000, 5, true).is_err());
    assert!(state.view.live && !state.view.in_guide());
}

#[test]
fn changing_touchpads_mid_zone_requires_lift_even_with_the_same_contact_id() {
    let now = Instant::now();
    for x in [0.04, 0.4] {
        let mut state = Runtime::default();
        let options = Zones { top: Binding::Level(Action::Volume), corners: true, ..Zones::default() };
        state.request_zones(Some(options), 0, 1000, 0, true).unwrap();
        for (source, ms, frame) in
            [(1, 0, touch(x, 0.04)), (2, 50, touch(x + 0.16, 0.04)), (2, 80, Frame::default())]
        {
            assert!(!state.receive_touchpad(source, Some(frame), 0, ms, ms, now + at(u64::from(ms))));
        }
        let zones = state.view.zones.as_ref().unwrap();
        assert!(zones.active.is_none() && zones.corner.is_none());
        assert_eq!(state.view.volume, Some(50));
        assert!(!state.receive_touchpad(1, Some(Frame::default()), 0, 85, 85, now + at(85)));
        for x in [0.4, 0.56] {
            assert!(!state.receive_touchpad(2, Some(touch(x, 0.04)), 0, 90, 90, now + at(90)));
        }
        assert_eq!(state.view.volume, Some(60));
        assert!(state.delivery.next(now + at(90)).is_none());
    }
}

#[test]
fn media_preview_cancels_on_interruption_and_never_reaches_system_controls() {
    let now = Instant::now();
    for stop in ["click", "split", "timeout", "focus", "escape", "edit"] {
        let mut state = Runtime::default();
        let options = Zones { top: Binding::Media(Media::Tracks), corners: true, ..Zones::default() };
        state.request_zones(Some(options), 0, 1000, 0, true).unwrap();
        for (ms, x) in [(0, 0.03), (40, 0.35)] {
            let frame = touch(x, 0.04);
            assert!(!state.receive_report(Some(frame), 0, ms, now + at(u64::from(ms))));
            assert!(state.delivery.next(now + at(u64::from(ms))).is_none());
        }
        let map = state.view.zones.as_ref().unwrap();
        assert_eq!(map.media, Some(MediaPreview { command: Command::Next, count: 2 }));
        assert!(map.corner.is_none());
        match stop {
            "click" => {
                let click = Frame { blocked: true, ..touch(0.60, 0.04) };
                assert!(!state.receive_report(Some(click), 0, 60, now + at(60)));
            }
            "split" => assert!(!state.receive_report(None, 0, 60, now + at(60))),
            "timeout" => state.input_tick(now + at(290), 290),
            "focus" => state.lost_focus(),
            "escape" => state.key(true, 60),
            _ => state.request_zones(Some(options), 1, 1000, 60, true).unwrap(),
        }
        assert_eq!(state.view.zones.is_none(), stop == "focus");
        assert!(state.view.zones.as_ref().and_then(|map| map.media).is_none());
        for frame in [touch(0.80, 0.04), Frame::default()] {
            assert!(!state.receive_report(Some(frame), 0, 300, now + at(300)));
            assert!(state.view.zones.as_ref().and_then(|map| map.media).is_none());
        }
        assert_eq!((state.view.volume, state.view.brightness, state.view.muted), (Some(50), Some(50), false));
        assert!(state.delivery.next(now + at(300)).is_none());
        assert!(state.indicator(now + at(300)).is_none());
    }
}

#[test]
fn timer_resolves_a_hold_once_between_reports_but_never_after_input_expires() {
    let now = Instant::now();
    for fresh in [false, true] {
        let mut state = Runtime::default();
        let zones = Zones { top: Binding::Level(Action::Volume), corners: true, ..Zones::default() };
        state.request_zones(Some(zones), 0, 1000, 0, true).unwrap();
        for ms in [0, 200, if fresh { 400 } else { 250 }] {
            assert!(!state.receive_report(Some(touch(0.96, 0.03)), 0, 10 + ms, now + at(u64::from(ms))));
        }
        for timestamp in [9, 509] {
            state.input_tick(now + at(499), timestamp);
            assert!(state.view.zones.as_ref().unwrap().corner.is_none());
        }
        state.input_tick(now + at(500), 510);
        let media = state.view.zones.as_mut().unwrap().media.take();
        assert_eq!(media, fresh.then_some(MediaPreview { command: Command::Mute, count: 1 }));
        let event = state.view.zones.as_mut().unwrap().corner.take();
        assert_eq!(event.map(|e| e.kind), fresh.then_some(CornerKind::Hold));
        state.input_tick(now + at(550), 560);
        state.receive_report(Some(Frame::default()), 0, 580, now + at(570));
        assert!(state.view.zones.as_ref().unwrap().corner.is_none());
        assert!(state.view.zones.as_ref().unwrap().media.is_none());
        assert!(state.delivery.next(now + at(570)).is_none());
    }
}

#[test]
fn queued_zone_input_checks_the_last_report_time_before_a_hold() {
    let now = Instant::now();
    let start = u32::MAX - 300;
    for gap in [249, 250, 500] {
        for timer in [false, true] {
            let mut state = Runtime::default();
            let options =
                Zones { top: Binding::Level(Action::Brightness), corners: true, ..Zones::default() };
            state.request_zones(Some(options), 0, 1000, 0, true).unwrap();
            // Drain all queued messages at one processing instant, across tick rollover.
            for ms in [0, 150, 300] {
                state.receive_report(Some(touch(0.05, 0.05)), 0, start.wrapping_add(ms), now);
            }
            let end = start.wrapping_add(300 + gap);
            if timer {
                state.input_tick(now, end);
            } else {
                state.receive_report(Some(Frame::default()), 0, end, now);
            }
            let event = state.view.zones.as_ref().unwrap().corner;
            assert_eq!(event.map(|e| e.kind), (gap < 250).then_some(CornerKind::Hold));
            assert!(state.delivery.next(now).is_none());
        }
    }
}

#[test]
fn a_late_timer_cannot_turn_a_hold_into_a_swipe() {
    let now = Instant::now();
    for motion in [499, 500, 501] {
        let mut state = Runtime::default();
        let options = Zones { top: Binding::Level(Action::Brightness), corners: true, ..Zones::default() };
        state.request_zones(Some(options), 0, 1000, 0, true).unwrap();
        for ms in [0, 200, 400, 490] {
            state.receive_report(Some(touch(0.05, 0.05)), 0, ms, now + at(u64::from(ms)));
        }
        state.receive_report(Some(touch(0.21, 0.05)), 0, motion, now + at(u64::from(motion)));
        state.input_tick(now + at(510), 510);
        let event = state.view.zones.as_ref().unwrap().corner;
        assert_eq!(event.map(|e| e.kind), (motion >= 500).then_some(CornerKind::Hold));
        assert_eq!(state.view.brightness, Some(if motion < 500 { 60 } else { 50 }));
    }
}

#[test]
fn escape_split_reports_and_timeouts_cancel_the_zone_until_lift() {
    let now = Instant::now();
    for x in [0.03, 0.35] {
        for interruption in ["escape", "split", "timeout"] {
            let mut state = Runtime::default();
            let options =
                Zones { top: Binding::Level(Action::Brightness), corners: true, ..Zones::default() };
            state.request_zones(Some(options), 0, 1000, 0, true).unwrap();
            state.receive_report(Some(touch(x, 0.05)), 0, 0, now);
            match interruption {
                "escape" => state.key(true, 10),
                "split" => assert!(!state.receive_report(None, 0, 10, now + at(10))),
                _ => state.poll(now + INPUT_TIMEOUT),
            }
            assert!(matches!(state.gesture, Gesture::Ignored(_)));
            for (i, frame) in [touch(0.55, 0.05), touch(0.65, 0.05), Frame::default()].into_iter().enumerate()
            {
                let ms = 260 + i as u32;
                assert!(!state.receive_report(Some(frame), 0, ms, now + at(u64::from(ms))));
                let map = state.view.zones.as_ref().unwrap();
                assert!(map.active.is_none() && map.corner.is_none());
            }
            assert_eq!(state.view.brightness, Some(50));
            assert!(matches!(state.gesture, Gesture::Idle));
        }
    }
}

#[test]
fn preview_uses_draft_typing_pause_for_keys_and_new_contacts() {
    let now = Instant::now();
    for (applied, draft) in [(0, 500), (500, 0)] {
        let mut state = Runtime::default();
        let saved = Settings { typing_ms: applied, ..Settings::default() };
        state.configure(saved, false);
        state.preview_settings(Some(Settings { typing_ms: draft, ..saved })).unwrap();
        assert_eq!(state.gesture_settings().typing_ms, draft);
        state.key(false, 20);
        assert_eq!(state.last_key, (draft > 0).then_some(20));
        for frame in [touch(0.03, 0.70), touch(0.03, 0.38)] {
            assert!(!state.receive_report(Some(frame), 0, 21, now));
        }
        assert_eq!(state.view.feedback, (draft > 0).then_some("Typing pause"));
        assert!(!state.receive_report(Some(Frame::default()), 0, 22, now));
        assert_eq!(state.view.feedback, None);
        assert_eq!(state.view.volume, Some(if draft == 0 { 70 } else { 50 }));
        state.preview_settings(None).unwrap();
        assert_eq!(state.gesture_settings(), saved);
        assert!(state.last_key.is_none());
        assert!(state.delivery.next(now).is_none());
    }
}

#[test]
fn calibration_collects_three_clean_lifts_and_never_dispatches_a_level() {
    let now = Instant::now();
    for (side, x) in [(Edge::Left, 0.22), (Edge::Right, 0.78)] {
        let mut state = Runtime::default();
        let draft = Settings { typing_ms: 500, ..Settings::default() };
        state.preview_settings(Some(draft)).unwrap();
        state.calibrate(Some(side)).unwrap();
        assert!(state.preview_settings(None).is_err());
        for (i, (from, to)) in [(0.8, 0.4), (0.2, 0.3), (0.98, 0.02), (0.1, 0.8)].into_iter().enumerate() {
            for frame in [touch(x, from), touch(x, to)] {
                assert!(!state.receive(Ok(frame), now));
            }
            assert_eq!(state.view.calibration.as_ref().unwrap().samples.len(), i);
            assert!(!state.receive(Ok(Frame::default()), now));
        }
        let data = serde_json::to_value(state.view.calibration.as_ref().unwrap()).unwrap();
        assert_eq!(data["samples"].as_array().unwrap().len(), 3);
        assert_eq!(
            data["samples"][0],
            serde_json::json!({
                "x": x, "y": 0.8_f32, "travel": 0.4_f32, "min_width": 20,
            })
        );
        assert!(data.get("stroke").is_none());
        assert_eq!((state.view.volume, state.view.brightness), (Some(50), Some(50)));
        assert!(state.delivery.next(now).is_none());
        assert!(state.indicator(now).is_none());
        state.calibrate(None).unwrap();
        assert!(state.view.calibration.is_none());
        assert_eq!(state.view.preview, Some(draft));
        assert!(!state.view.live);
        state.configure(Settings::default(), true);
        assert!(state.calibrate(Some(side)).is_err());
        assert!(state.view.live);
        assert!(state.view.calibration.is_none());
    }
}

#[test]
fn calibration_rounding_boundary_replays_at_the_native_step_count() {
    // Same input as the speed selection regression in tests-web/model.test.mjs.
    let travel = 860.0_f32 / 7963.0;
    let now = Instant::now();
    for (speed, points) in [(4, 8), (5, 12)] {
        for (start, end, sign) in [(travel, 0.0, 1), (0.0, travel, -1)] {
            let mut state = Runtime::default();
            let mut draft = Settings::default();
            draft.left.sensitivity = speed;
            state.preview_settings(Some(draft)).unwrap();
            for frame in [touch(0.03, start), touch(0.03, end), Frame::default()] {
                assert!(!state.receive(Ok(frame), now));
            }
            assert_eq!(state.view.volume, Some(50 + sign * points));
            assert!(state.delivery.next(now).is_none());
        }
    }
}

#[test]
fn changing_touchpads_discards_partial_or_complete_calibration_and_requires_lift() {
    let now = Instant::now();
    for count in [0, 1, 3] {
        let mut state = Runtime::default();
        state.calibrate(Some(Edge::Left)).unwrap();
        let epoch = state.view.preview_epoch;
        let swipe = || [touch(0.03, 0.8), touch(0.03, 0.4), Frame::default()];
        for _ in 0..count {
            for frame in swipe() {
                assert!(!state.receive_touchpad(1, Some(frame), 0, 0, 0, now));
            }
        }
        if count < 3 {
            assert!(!state.receive_touchpad(1, Some(touch(0.03, 0.8)), 0, 0, 0, now));
        }
        assert!(!state.receive_touchpad(2, None, 8, 0, 0, now));
        let before = state.view.calibration.as_ref().unwrap();
        assert_eq!(before.samples.len(), count);
        assert!(serde_json::to_value(before).unwrap().get("source").is_none());
        for frame in swipe() {
            assert!(!state.receive_touchpad(2, Some(frame), 0, 0, 0, now));
        }
        assert_eq!(state.view.preview_epoch, epoch + 1);
        assert!(state.request_calibration(None, epoch, 1000, 1, true).is_err());
        assert!(state.view.calibration.as_ref().unwrap().samples.is_empty());
        for frame in swipe() {
            assert!(!state.receive_touchpad(2, Some(frame), 0, 0, 0, now));
        }
        assert_eq!(state.view.calibration.as_ref().unwrap().samples.len(), 1);
        assert!(state.delivery.next(now).is_none());
    }
}

#[test]
fn calibration_rejects_expired_and_superseded_commands_before_mutating() {
    let mut state = Runtime::default();
    let first = state.view.preview_epoch;
    for now in [4000, 4001] {
        assert!(state.request_calibration(Some(Edge::Left), first, 4000, now, true).is_err());
        assert!(state.view.calibration.is_none());
        assert_eq!(state.view.preview_epoch, first);
    }
    state.request_calibration(Some(Edge::Right), first, 8000, 7999, true).unwrap();
    for stale in [None, Some(Edge::Left)] {
        assert!(state.request_calibration(stale, first, 9000, 8000, true).is_err());
        assert_eq!(state.view.calibration.as_ref().unwrap().side, Edge::Right);
        assert_eq!(state.view.preview_epoch, first + 1);
    }
}

#[test]
fn focus_loss_invalidates_pending_starts_and_discards_an_active_swipe() {
    let mut state = Runtime::default();
    let now = Instant::now();
    let side = Some(Edge::Left);
    let first = state.view.preview_epoch;
    assert!(state.request_calibration(side, first, 4000, 0, false).is_err());
    state.lost_focus();
    assert!(state.request_calibration(side, first, 4000, 1, true).is_err());
    assert!(state.view.calibration.is_none());
    state.request_calibration(side, state.view.preview_epoch, 4000, 2, true).unwrap();
    state.receive(Ok(touch(0.04, 0.8)), now);
    state.lost_focus();
    assert!(state.view.calibration.is_none());
    state.receive(Ok(touch(0.04, 0.3)), now + at(2));
    state.receive(Ok(Frame::default()), now + at(3));
    assert_eq!(state.view.volume, Some(50));
    assert_eq!(state.view.feedback, None);
    assert!(state.delivery.next(now + at(3)).is_none());
}

#[test]
fn calibration_fits_a_curve_even_when_the_finger_returns_to_its_starting_inset() {
    let now = Instant::now();
    for (side, start, middle) in [(Edge::Left, 0.12, 0.15), (Edge::Right, 0.88, 0.85)] {
        let mut state = Runtime::default();
        state.calibrate(Some(side)).unwrap();
        for x in [start, middle] {
            for frame in [touch(start, 0.8), touch(x, 0.6), touch(start, 0.4), Frame::default()] {
                state.receive(Ok(frame), now);
            }
        }
        let data = serde_json::to_value(state.view.calibration.as_ref().unwrap()).unwrap();
        assert_eq!(data["samples"][0]["min_width"], 10);
        assert_eq!(data["samples"][1]["min_width"], 13);
        state.calibrate(None).unwrap();
        for width in [12, 13] {
            let mut settings = Settings::default();
            settings.left.width = width;
            settings.right.width = width;
            state.preview_settings(Some(settings)).unwrap();
            state.receive(Ok(touch(start, 0.8)), now);
            state.receive(Ok(touch(middle, 0.6)), now);
            assert_eq!(state.view.edge, (width == 13).then_some(side));
            state.receive(Ok(Frame::default()), now);
        }
    }
}

#[test]
fn rejected_samples_require_lift_and_leave_room_for_a_retry() {
    let now = Instant::now();
    let mut other = touch(0.04, 0.2);
    other.touches[0].id += 1;
    let mut multi = touch(0.04, 0.5);
    multi.touches.push(Touch { id: 8, x: 0.4, y: 0.1 });
    let click = Frame { blocked: true, ..touch(0.04, 0.5) };
    for (frame, reason) in [
        (Some(multi), "Second finger"),
        (None, "Second finger"),
        (Some(click), "Click"),
        (Some(other), "Touch interrupted"),
        (Some(touch(f32::NAN, 0.2)), "Touch interrupted"),
        (Some(touch(0.12, 0.68)), "Moved sideways"),
    ] {
        let mut state = Runtime::default();
        state.calibrate(Some(Edge::Left)).unwrap();
        state.receive(Ok(touch(0.04, 0.7)), now);
        state.receive_report(frame, 0, 0, now);
        for end in [0.5, 0.1] {
            state.receive(Ok(touch(0.04, end)), now);
        }
        state.receive(Ok(Frame::default()), now);
        let session = state.view.calibration.as_ref().unwrap();
        assert!(session.samples.is_empty());
        assert!(session.message.unwrap().starts_with(reason));
        for frame in [touch(0.04, 0.8), touch(0.04, 0.2), Frame::default()] {
            state.receive(Ok(frame), now);
        }
        assert_eq!(state.view.calibration.as_ref().unwrap().samples.len(), 1);
        state.calibrate(Some(Edge::Left)).unwrap();
        assert!(state.view.calibration.as_ref().unwrap().samples.is_empty());
    }
}

#[test]
fn calibration_discards_short_outside_paused_and_interrupted_swipes() {
    let now = Instant::now();
    let mut state = Runtime::default();
    state.preview_settings(Some(Settings { typing_ms: 100, ..Settings::default() })).unwrap();
    state.calibrate(Some(Edge::Right)).unwrap();
    for (x, end, reason) in
        [(0.9, 0.8, "Too short"), (0.9, 0.71, "Too short"), (0.7799, 0.2, "Started outside")]
    {
        for frame in [touch(x, 0.8), touch(x, end), Frame::default()] {
            state.receive(Ok(frame), now);
        }
        assert!(state.view.calibration.as_ref().unwrap().message.unwrap().starts_with(reason));
    }
    state.key(false, 0);
    state.receive(Ok(touch(0.9, 0.8)), now);
    assert!(state.view.calibration.as_ref().unwrap().message.unwrap().starts_with("Typing pause"));
    state.receive(Ok(Frame::default()), now);
    for frame in [touch(0.9, 0.8), touch(0.9, 0.2)] {
        state.receive_report(Some(frame), 0, 100, now);
    }
    state.receive(Ok(Frame::default()), now + INPUT_TIMEOUT);
    let session = state.view.calibration.as_ref().unwrap();
    assert!(session.message.unwrap().starts_with("Touch interrupted"));
    assert!(session.samples.is_empty());
    state.receive_report(Some(touch(0.9, 0.8)), 0, 400, now + at(400));
    state.calibrate(None).unwrap();
    state.receive_report(Some(touch(0.9, 0.1)), 0, 410, now + at(410));
    assert!(state.view.calibration.is_none());
    assert_eq!(state.view.brightness, Some(50));
    assert!(state.delivery.next(now + at(410)).is_none());
}

#[derive(serde::Deserialize)]
struct Trace {
    name: String,
    level: i32,
    path: Vec<f32>,
    expected: i32,
}

impl Trace {
    // Preserve the turning points and duration. Only the sampling rate changes.
    fn frames(&self, x: f32, count: u64) -> Vec<(Duration, Frame)> {
        let mut frames = vec![(Duration::ZERO, touch(x, self.path[0]))];
        for (leg, pair) in self.path.windows(2).enumerate() {
            for i in 1..=count {
                let y = pair[0] + (pair[1] - pair[0]) * (i as f32 / count as f32);
                frames.push((at(150 * leg as u64 + 150 * i / count), touch(x, y)));
            }
        }
        frames.push((at(150 * (self.path.len() as u64 - 1) + 1), Frame::default()));
        frames
    }
}

// A deterministic device with a controlled clock. Exercise the same ticket,
// target resolution and completion path as a real read followed by a write.
fn deliver(state: &mut Runtime, now: Instant, expected: Action, level: &mut i32) {
    let ticket = state.delivery.next(now).expect("pending adjustment");
    assert_eq!(ticket.action, expected);
    let target = state.delivery.target(ticket, *level, now).unwrap();
    assert!((0..=100).contains(&target));
    *level = target;
    state.complete(ticket, Outcome::Level { value: target, observed_mute: Some(false) }, now);
}

#[test]
fn a_second_pad_cannot_rearm_the_first_pad_before_its_own_lift() {
    use gliscor::replay::Replay;

    for live in [false, true] {
        let mut state = Runtime::default();
        let mut replay = Replay::new(Settings::default()).unwrap();
        state.configure(Settings::default(), live);
        state.view.volume = Some(50);
        let now = Instant::now();
        for (source, ms, y) in [
            (1, 0, Some(0.75)),
            (2, 10, Some(0.25)),
            (2, 20, None),
            (1, 30, Some(0.75)),
            (2, 40, None),
            (1, 50, Some(0.25)),
        ] {
            let frame = || y.map_or_else(Frame::default, |y| touch(0.04, y));
            replay.receive(source, ms, Some(frame()));
            let at_report = now + at(u64::from(ms));
            assert!(!state.receive_touchpad(source, Some(frame()), 0, ms, ms, at_report));
            assert_eq!(replay.snapshot().volume, Some(50));
            assert_eq!(state.view.volume, replay.snapshot().volume);
            assert!(state.delivery.next(at_report).is_none());
        }
        // A genuine lift must allow the very next swipe.
        for (ms, y) in [(60, None), (70, Some(0.75)), (150, Some(0.25))] {
            let frame = || y.map_or_else(Frame::default, |y| touch(0.04, y));
            replay.receive(1, ms, Some(frame()));
            let woke = state.receive_touchpad(1, Some(frame()), 0, ms, ms, now + at(u64::from(ms)));
            assert_eq!(woke, live && ms == 150);
        }
        assert_eq!(replay.snapshot().volume, Some(80));
        assert_eq!(state.view.volume, Some(if live { 50 } else { 80 }));
        assert_eq!(state.delivery.next(now + at(150)).is_some(), live);
    }
}

#[test]
fn a_center_contact_cannot_acquire_an_edge_when_the_first_pad_lifts() {
    use gliscor::replay::Replay;

    for live in [false, true] {
        let mut state = Runtime::default();
        let mut replay = Replay::new(Settings::default()).unwrap();
        state.configure(Settings::default(), live);
        state.view.volume = Some(50);
        let now = Instant::now();
        for (source, ms, position) in [
            (1, 0, Some((0.04, 0.75))),
            (2, 10, Some((0.5, 0.75))),
            (1, 20, None),
            (2, 30, Some((0.04, 0.75))),
            (2, 40, Some((0.04, 0.25))),
            (2, 50, None),
            (2, 60, Some((0.04, 0.75))),
            (2, 70, Some((0.04, 0.25))),
        ] {
            let frame = || position.map_or_else(Frame::default, |(x, y)| touch(x, y));
            let time = now + at(u64::from(ms));
            replay.receive(source, ms, Some(frame()));
            let woke = state.receive_touchpad(source, Some(frame()), 0, ms, ms, time);
            assert_eq!(woke, live && ms == 70);
            assert_eq!(state.delivery.next(time).is_some(), woke);
            assert_eq!(state.view.volume, Some(if !live && ms == 70 { 80 } else { 50 }));
            assert_eq!(replay.snapshot().volume, Some(if ms == 70 { 80 } else { 50 }));
        }
    }
}

#[test]
fn unrelated_lifts_preserve_queued_output_without_extending_the_contact() {
    let now = Instant::now();
    let mut state = Runtime::default();
    state.configure(Settings::default(), true);
    state.receive_touchpad(1, Some(touch(0.04, 0.75)), 0, 0, 0, now);
    assert!(state.receive_touchpad(1, Some(touch(0.04, 0.25)), 0, 10, 10, now + at(10)));
    let ticket = state.delivery.next(now + at(10)).unwrap();
    state.receive_touchpad(2, Some(Frame::default()), 0, 259, 259, now + at(259));
    assert_eq!(state.delivery.next(now + at(259)), Some(ticket));
    assert_eq!(state.view.edge, Some(Edge::Left));
    state.input_tick(now + at(260), 260);
    assert!(state.delivery.next(now + at(260)).is_none());
    assert!(state.view.touches.is_empty());
    state.receive_touchpad(2, Some(Frame::default()), 0, 261, 261, now + at(261));
    state.receive_touchpad(1, Some(touch(0.04, 0.75)), 0, 262, 262, now + at(262));
    assert!(!state.receive_touchpad(1, Some(touch(0.04, 0.25)), 0, 263, 263, now + at(263)));
}

#[test]
fn ordinary_edge_swipes_cannot_join_contacts_with_the_same_id_on_different_pads() {
    let now = Instant::now();
    for live in [false, true] {
        let mut state = Runtime::default();
        state.configure(Settings::default(), live);
        state.view.volume = Some(50);
        for (source, ms, frame) in [
            (1, 0, touch(0.04, 0.75)),
            (2, 10, touch(0.04, 0.25)),
            (2, 20, Frame::default()),
        ] {
            assert!(!state.receive_touchpad(source, Some(frame), 0, ms, ms, now + at(u64::from(ms))));
        }
        assert_eq!(state.view.volume, Some(50));
        assert!(state.delivery.next(now + at(20)).is_none());
        // Switching pads after a clean lift must allow the very next swipe.
        assert!(!state.receive_touchpad(1, Some(Frame::default()), 0, 25, 25, now + at(25)));
        assert!(!state.receive_touchpad(1, Some(touch(0.04, 0.75)), 0, 30, 30, now + at(30)));
        assert!(!state.receive_touchpad(2, Some(Frame::default()), 0, 40, 40, now + at(40)));
        assert_eq!(state.receive_touchpad(1, Some(touch(0.04, 0.25)), 0, 50, 50, now + at(50)), live);
        assert_eq!(state.view.volume, Some(if live { 50 } else { 80 }));
        assert_eq!(state.delivery.next(now + at(50)).is_some(), live);
    }
}

#[test]
fn only_live_wakes_delivery_for_the_same_half_height_swipe() {
    let start = Instant::now();
    let moved = start + at(80);
    for live in [false, true] {
        let mut state = Runtime::default();
        state.configure(Settings::default(), live);
        state.view.volume = Some(50);
        assert!(!state.receive(Ok(touch(0.04, 0.75)), start));
        assert_eq!(state.receive(Ok(touch(0.04, 0.25)), moved), live);
        let mut device = 50;
        if live {
            assert_eq!(state.view.volume, Some(50));
            deliver(&mut state, moved, Action::Volume, &mut device);
        }
        assert_eq!(device, if live { 80 } else { 50 });
        assert_eq!(state.view.volume, Some(80));
        assert!(state.delivery.next(moved).is_none());
    }
}

#[test]
fn replay_preview_and_live_with_immediate_and_delayed_writes() {
    let cases: Vec<Trace> = serde_json::from_str(include_str!("../../../tests-web/swipes.json")).unwrap();
    let start = Instant::now();
    for case in cases {
        for (x, action) in [(0.02, Action::Volume), (0.98, Action::Brightness)] {
            for count in [1, 2, 3, 10, 50] {
                let mut zones = Runtime::default();
                zones.request_zones(Some(Zones::default()), 0, 1000, 0, true).unwrap();
                *zones.view.level(action) = Some(case.level);
                for (offset, frame) in case.frames(x, count) {
                    assert!(!zones.receive(Ok(frame), start + offset));
                }
                assert_eq!(*zones.view.level(action), Some(case.expected), "{} / {count}", case.name);
                assert!(zones.delivery.next(start).is_none());
                for delay in [Duration::ZERO, at(60), at(400)] {
                    let mut preview = Runtime::default();
                    *preview.view.level(action) = Some(case.level);
                    let mut live = Runtime::default();
                    live.configure(Settings::default(), true);
                    let mut device = case.level;
                    let mut ready = start + delay;
                    let mut activated = false;
                    for (offset, frame) in case.frames(x, count) {
                        let now = start + offset;
                        let copy = Frame { touches: frame.touches.clone(), blocked: frame.blocked };
                        assert!(!preview.receive(Ok(copy), now));
                        live.receive(Ok(frame), now);
                        activated |= matches!(live.gesture, Gesture::Tracking { active: true, .. });
                        if now >= ready && live.delivery.next(now).is_some() {
                            deliver(&mut live, now, action, &mut device);
                            ready = now + delay;
                        }
                    }
                    if live.delivery.next(ready).is_some() {
                        deliver(&mut live, ready, action, &mut device);
                    }
                    assert_eq!(activated, case.path.iter().any(|y| (case.path[0] - y).abs() >= 0.04));
                    assert_eq!(*preview.view.level(action), Some(case.expected), "{}", case.name);
                    assert_eq!(device, case.expected, "{} / {count} / {delay:?}", case.name);
                    assert!(preview.delivery.next(ready).is_none());
                    assert!(live.delivery.next(ready).is_none());
                }
            }
        }
    }
}

fn live_swipe(now: Instant) -> Runtime {
    let mut state = Runtime::default();
    state.configure(Settings::default(), true);
    assert!(!state.receive(Ok(touch(0.02, 0.75)), now));
    assert!(state.receive(Ok(touch(0.02, 0.65)), now));
    state
}

#[test]
fn irregular_reports_match_on_both_edges_for_every_tuning() {
    let start = Instant::now();
    // A 36% stroke, including a batched report and a stationary interval.
    // Expected deltas are whole two-point steps for each sensitivity.
    for width in 6..=22 {
        for (sensitivity, points) in [(1, 12), (2, 16), (3, 22), (4, 30), (5, 40)] {
            for reverse in [false, true] {
                let mut settings = Settings::default();
                for side in [&mut settings.left, &mut settings.right] {
                    side.width = width;
                    side.sensitivity = sensitivity;
                    side.reverse = reverse;
                }
                let cut = f32::from(width) / 100.0;
                let right = f32::from(100 - width) / 100.0;
                for (x, action, direction) in [(cut, Action::Volume, 1), (right, Action::Brightness, -1)] {
                    let mut preview = Runtime::default();
                    preview.configure(settings, false);
                    let mut live = Runtime::default();
                    live.configure(settings, true);
                    for (ms, travel) in
                        [(0, 0.0), (1, 0.003), (1, 0.04), (9, 0.12), (86, 0.12), (111, 0.257), (201, 0.36)]
                    {
                        let y = 0.5 - direction as f32 * travel;
                        assert!(!preview.receive(Ok(touch(x, y)), start + at(ms)));
                        live.receive(Ok(touch(x, y)), start + at(ms));
                    }
                    live.receive(Ok(Frame::default()), start + at(202));
                    let expected = 50 + points * direction * if reverse { -1 } else { 1 };
                    assert_eq!(*preview.view.level(action), Some(expected));
                    let mut level = 50;
                    deliver(&mut live, start + at(400), action, &mut level);
                    assert_eq!(level, expected);
                    assert!(live.delivery.next(start + at(401)).is_none());
                }
            }
        }
    }
}

#[test]
fn preview_draft_isolated_from_saved_settings_and_live_output() {
    let now = Instant::now();
    let mut state = Runtime::default();
    let saved = state.view.settings;
    let mut draft = saved;
    draft.left.width = 6;
    draft.left.sensitivity = 1;
    draft.left.reverse = true;
    draft.right.width = 22;
    draft.right.sensitivity = 5;
    state.preview_settings(Some(draft)).unwrap();
    assert_eq!(state.view.settings, saved);
    for (x, edge) in [(0.06, Some(Edge::Left)), (0.0601, None), (0.7799, None), (0.78, Some(Edge::Right))] {
        assert!(!state.receive(Ok(touch(x, 0.6)), now));
        assert_eq!(state.view.edge, edge);
        assert!(!state.receive(Ok(touch(x, 0.24)), now));
        state.receive(Ok(Frame::default()), now);
    }
    assert_eq!(state.view.volume, Some(38));
    assert_eq!(state.view.brightness, Some(90));
    assert!(state.delivery.next(now).is_none());
    assert!(state.indicator(now).is_none());

    state.preview_settings(None).unwrap();
    state.configure(saved, true);
    assert!(state.preview_settings(Some(draft)).is_err());
    state.receive(Ok(touch(0.1, 0.6)), now);
    assert!(state.receive(Ok(touch(0.1, 0.24)), now));
    let mut level = 50;
    deliver(&mut state, now, Action::Volume, &mut level);
    assert_eq!(level, 72);
}

#[test]
fn mapping_edits_cancel_until_lift_and_invalid_drafts_leave_the_last_preview_intact() {
    let now = Instant::now();
    let mut state = Runtime::default();
    let mut draft = state.view.settings;
    draft.left.action = Action::Brightness;
    state.receive(Ok(touch(0.03, 0.8)), now);
    state.preview_settings(Some(draft)).unwrap();
    assert_eq!(state.view.edge, None);
    state.receive(Ok(touch(0.03, 0.5)), now);
    state.receive(Ok(touch(0.03, 0.2)), now);
    assert_eq!(state.view.volume, Some(50));
    assert_eq!(state.view.brightness, Some(50));
    let mut invalid = draft;
    invalid.right.sensitivity = 0;
    assert!(state.preview_settings(Some(invalid)).is_err());
    assert_eq!(state.view.preview, Some(draft));
    state.receive(Ok(Frame::default()), now);
    state.receive(Ok(touch(0.03, 0.8)), now);
    state.receive(Ok(touch(0.03, 0.3)), now);
    assert_eq!(state.view.brightness, Some(80));
    state.preview_settings(None).unwrap();
    state.receive(Ok(touch(0.03, 0.5)), now);
    assert_eq!(state.view.edge, None);
    state.receive(Ok(Frame::default()), now);
    state.receive(Ok(touch(0.03, 0.8)), now);
    state.receive(Ok(touch(0.03, 0.3)), now);
    assert_eq!(state.view.volume, Some(80));
    state.configure(draft, false);
    assert_eq!(state.view.settings, draft);
    assert!(state.view.preview.is_none());
}

#[test]
fn tray_pause_during_a_held_swipe_drops_the_write_and_requires_a_lift() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    let settings = Settings { hold: true, ..state.view.settings };
    state.view.settings = settings;
    state.pointer_state(true, true);
    let ticket = state.delivery.next(now).unwrap();
    assert_eq!(state.target(ticket, 50, false, now), Some(56));
    assert!(state.holding(now) && state.indicator(now).is_some());
    state.configure(settings, false);
    assert!(!state.holding(now) && state.indicator(now).is_none());
    assert!(!state.can_write(ticket, now));
    state.configure(settings, true);
    state.complete(ticket, Outcome::Level { value: 56, observed_mute: Some(false) }, now);
    assert_eq!(state.view.volume, None);
    assert!(!state.receive(Ok(touch(0.02, 0.20)), now));
    assert!(!state.holding(now) && state.indicator(now).is_none());
    state.receive(Ok(Frame::default()), now);
    state.receive(Ok(touch(0.02, 0.75)), now);
    assert!(state.receive(Ok(touch(0.02, 0.25)), now));
    assert!(state.holding(now));
}

#[test]
fn disabling_the_indicator_suppresses_pending_confirmed_and_failed_levels() {
    let now = Instant::now();
    for outcome in [Outcome::Level { value: 56, observed_mute: Some(true) }, Outcome::Failed] {
        let mut state = live_swipe(now);
        state.view.settings.indicator = false;
        let ticket = state.delivery.next(now).unwrap();
        assert_eq!(state.target(ticket, 50, true, now), Some(56));
        assert!(state.indicator(now).is_none());
        state.complete(ticket, outcome, now);
        assert!(state.indicator(now).is_none());
        assert_eq!(state.view.error.is_some(), outcome == Outcome::Failed);
    }
}

#[test]
fn cancellation_during_read_discards_the_target_until_lift() {
    let now = Instant::now();
    let mut other = touch(0.02, 0.25);
    other.touches[0].id = 9;
    let mut multi = touch(0.02, 0.35);
    multi.touches.push(Touch { id: 4, x: 0.98, y: 0.5 });
    for (frame, reason) in [
        (Frame { blocked: true, ..Frame::default() }, Cancel::Blocked),
        (other, Cancel::ChangedContact),
        (multi, Cancel::MultipleContacts),
        (touch(0.4, 0.5), Cancel::Drift),
        (touch(0.02, f32::NAN), Cancel::InvalidPosition),
        (touch(-0.01, 0.5), Cancel::InvalidPosition),
        (touch(0.02, 1.01), Cancel::InvalidPosition),
    ] {
        let mut state = live_swipe(now);
        let old = state.delivery.next(now).unwrap();
        assert!(!state.receive(Ok(frame), now));
        assert!(matches!(state.gesture, Gesture::Ignored(r) if r == reason));
        assert!(!state.receive(Ok(touch(0.02, 0.1)), now));
        assert_eq!(state.delivery.target(old, 50, now), None);
        state.complete(old, Outcome::Level { value: 56, observed_mute: Some(false) }, now);
        assert_eq!(state.view.volume, None);
        state.receive(Ok(Frame::default()), now);
        state.receive(Ok(touch(0.02, 0.75)), now);
        assert!(state.receive(Ok(touch(0.02, 0.25)), now));
    }
}

#[test]
fn center_starts_and_disabled_edges_never_enqueue() {
    let now = Instant::now();
    for (x, reason) in [(0.5, Cancel::Outside), (0.02, Cancel::Disabled)] {
        let mut state = Runtime::default();
        let mut settings = Settings::default();
        settings.left.action = Action::Off;
        state.configure(settings, true);
        state.receive(Ok(touch(x, 0.75)), now);
        assert!(matches!(state.gesture, Gesture::Ignored(r) if r == reason));
        assert!(!state.receive(Ok(touch(0.98, 0.25)), now));
        assert!(state.delivery.next(now).is_none());
    }
}

#[test]
fn updates_during_read_and_write_use_the_latest_target() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    let first = state.delivery.next(now).unwrap();
    state.receive(Ok(touch(0.02, 0.25)), now + at(50));
    assert_eq!(state.delivery.target(first, 50, now + at(90)), Some(80));
    state.receive(Ok(touch(0.02, 0.75)), now + at(100));
    state.receive(Ok(Frame::default()), now + at(101));
    state.complete(first, Outcome::Level { value: 80, observed_mute: Some(false) }, now + at(102));
    let mut level = 80;
    deliver(&mut state, now + at(110), Action::Volume, &mut level);
    assert_eq!(level, 50);
    assert!(state.delivery.next(now + at(111)).is_none());
}

#[test]
fn newer_input_does_not_renew_an_expired_write_or_lose_its_own_target() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    state.view.volume = Some(50);
    let ticket = state.delivery.next(now).unwrap();
    assert_eq!(state.target(ticket, 50, false, now + at(10)), Some(56));
    state.receive(Ok(touch(0.02, 0.55)), now + at(180));
    state.receive(Ok(touch(0.02, 0.25)), now + at(360));
    state.receive(Ok(Frame::default()), now + at(361));
    assert!(state.can_write(ticket, now + at(499)));
    assert!(!state.can_write(ticket, now + at(500)));
    state.complete(ticket, Outcome::Skipped, now + at(500));
    assert_eq!(state.view.volume, Some(50));
    assert!(state.view.error.is_none() && state.indicator(now + at(500)).is_none());
    let mut level = 50;
    deliver(&mut state, now + at(520), Action::Volume, &mut level);
    assert_eq!(level, 80);
    assert!(state.delivery.next(now + at(521)).is_none());
}

#[test]
fn missing_readback_preserves_later_movement_without_confirming_or_repeating_the_write() {
    let now = Instant::now();
    for more in [false, true] {
        let mut state = live_swipe(now);
        let ticket = state.delivery.next(now).unwrap();
        assert_eq!(state.target(ticket, 50, false, now), Some(56));
        if more {
            state.receive(Ok(touch(0.02, 0.25)), now + at(1));
        }
        state.receive(Ok(Frame::default()), now + at(2));
        state.complete(ticket, Outcome::Unverified, now + at(3));
        assert_eq!(state.view.volume, None);
        assert_eq!(state.view.error, Some("Change applied. Windows did not report the new level."));
        if more {
            let mut level = 56;
            deliver(&mut state, now + at(20), Action::Volume, &mut level);
            assert_eq!(level, 80);
            assert!(state.view.error.is_none());
        }
        assert!(state.delivery.next(now + at(22)).is_none());
    }
}

#[test]
fn pre_change_lift_decoded_after_a_device_change_cannot_rearm_input() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    let old = state.signals.epoch();
    state.signals.notify(Event::Display);
    state.receive_report(Some(Frame::default()), old, 0, now);
    state.receive(Ok(touch(0.02, 0.75)), now);
    assert!(!state.receive(Ok(touch(0.02, 0.25)), now));
    assert!(state.delivery.next(now).is_none());
    state.receive(Ok(Frame::default()), now);
    state.receive(Ok(touch(0.02, 0.75)), now);
    assert!(state.receive(Ok(touch(0.02, 0.25)), now));
}

#[test]
fn consecutive_swipes_finish_in_order_even_with_the_same_action() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    state.receive(Ok(Frame::default()), now);
    for x in [0.02, 0.98] {
        state.receive(Ok(touch(x, 0.25)), now);
        state.receive(Ok(touch(x, 0.75)), now);
        state.receive(Ok(Frame::default()), now);
    }
    let mut volume = 98;
    let mut brightness = 50;
    deliver(&mut state, now, Action::Volume, &mut volume);
    assert_eq!(volume, 100);
    deliver(&mut state, now, Action::Volume, &mut volume);
    assert_eq!(volume, 70);
    deliver(&mut state, now, Action::Brightness, &mut brightness);
    assert_eq!(brightness, 20);
}

#[test]
fn expiry_pause_settings_and_disconnect_invalidate_delayed_reads() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    let old = state.delivery.next(now + at(499)).unwrap();
    assert_eq!(state.delivery.target(old, 50, now + at(500)), None);
    for reset in [false, true] {
        let mut state = live_swipe(now);
        let old = state.delivery.next(now).unwrap();
        state.configure(Settings::default(), reset);
        state.configure(Settings::default(), true);
        assert_eq!(state.delivery.target(old, 50, now), None);
        assert!(!state.receive(Ok(touch(0.02, 0.25)), now));
    }
    let mut state = live_swipe(now);
    let old = state.delivery.next(now).unwrap();
    assert!(!state.receive(Err("disconnected"), now));
    assert!(!state.receive(Ok(touch(0.02, 0.25)), now));
    assert_eq!(state.delivery.target(old, 50, now), None);
}

#[test]
fn interrupted_write_cannot_cross_session_or_device_boundaries() {
    for (event, recovery) in [
        (Event::Suspend, Some(Event::Resume)),
        (Event::Lock, Some(Event::Unlock)),
        (Event::Disconnect, Some(Event::Connect)),
        (Event::Audio, None),
        (Event::Display, None),
        (Event::Device, None),
    ] {
        let now = Instant::now();
        let mut state = live_swipe(now);
        let old = state.delivery.next(now).unwrap();
        assert_eq!(state.target(old, 50, false, now), Some(56));
        assert!(state.can_write(old, now));
        state.signals.notify(event);
        assert!(!state.can_write(old, now + at(1)));
        assert!(state.view.edge.is_none() && state.view.touches.is_empty());
        if let Some(resume) = recovery {
            state.receive(Ok(Frame::default()), now);
            assert!(!state.receive(Ok(touch(0.02, 0.75)), now));
            assert!(state.view.edge.is_none());
            state.signals.notify(resume);
        }
        assert!(!state.receive(Ok(touch(0.02, 0.25)), now + at(2)));
        state.receive(Ok(Frame::default()), now + at(3));
        state.receive(Ok(touch(0.02, 0.75)), now + at(4));
        assert!(state.receive(Ok(touch(0.02, 0.25)), now + at(5)));
        state.complete(old, Outcome::Level { value: 56, observed_mute: Some(true) }, now + at(6));
        assert_eq!(state.view.volume, None);
        let mut new_device = 13;
        deliver(&mut state, now + at(7), Action::Volume, &mut new_device);
        assert_eq!(new_device, 43);
        assert!(state.delivery.next(now + at(8)).is_none());
    }
}

#[test]
fn resume_does_not_unlock_a_locked_session() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    let ticket = state.delivery.next(now).unwrap();
    for event in [Event::Lock, Event::Suspend, Event::Resume] {
        state.signals.notify(event);
    }
    assert_eq!(state.target(ticket, 50, false, now), None);
    state.receive(Ok(Frame::default()), now);
    state.receive(Ok(touch(0.02, 0.75)), now);
    assert!(state.view.edge.is_none());
    assert_eq!(state.view.status, "Input paused");
    state.signals.notify(Event::Unlock);
    state.receive(Ok(Frame::default()), now);
    state.receive(Ok(touch(0.02, 0.75)), now);
    assert_eq!(state.view.edge, Some(Edge::Left));
}

#[test]
fn pointer_hold_requires_activation_live_and_an_isolated_pad() {
    let now = Instant::now();
    let mut state = Runtime::default();
    let settings = Settings { hold: true, ..Settings::default() };
    state.configure(settings, true);
    state.receive(Ok(touch(0.02, 0.75)), now);
    state.pointer_state(true, true);
    assert!(!state.holding(now));
    state.receive(Ok(touch(0.02, 0.5)), now);
    assert!(state.holding(now));
    state.pointer_state(false, false);
    assert!(!state.holding(now));
    state.pointer_state(true, true);
    state.key(true, 0);
    assert!(!state.holding(now));
    assert!(state.delivery.next(now).is_none());
    state.receive(Ok(Frame::default()), now);
    state.configure(settings, false);
    state.receive(Ok(touch(0.02, 0.75)), now);
    state.receive(Ok(touch(0.02, 0.5)), now);
    assert!(!state.holding(now));
}

#[test]
fn immediate_hold_waits_for_a_real_hook_even_on_an_isolated_pad() {
    let now = Instant::now();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.cursor.left.travel = 0;
    let mut state = Runtime::default();
    state.configure(settings, false);
    state.pointer_state(true, false);
    state.configure(settings, true);
    assert!(state.view.hold_available);
    assert!(!state.receive(Ok(touch(0.02, 0.75)), now));
    assert!(!state.holding(now) && !state.snapshot(now).hold_ready);
    state.pointer_state(true, false); // Isolated, but installation failed.
    assert!(!state.view.hold_available && !state.snapshot(now).hold_ready);
    state.pointer_state(true, true); // The next retry succeeded.
    assert!(state.holding(now) && state.snapshot(now).hold_ready);
    state.pointer_state(true, false);
    assert!(!state.holding(now));
    state.configure(settings, false);
    state.receive(Ok(Frame::default()), now);
    state.receive(Ok(touch(0.02, 0.75)), now);
    assert!(state.snapshot(now).hold_ready && !state.holding(now));
}

#[test]
fn losing_pointer_isolation_requires_lift_even_if_the_mouse_is_removed() {
    let now = Instant::now();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.cursor.left.travel = 0;
    let mut state = Runtime::default();
    state.configure(settings, true);
    state.pointer_state(true, true);
    let finger = || Some(touch(0.02, 0.75));
    state.receive_touchpad(1, finger(), 0, 0, 0, now);
    assert!(state.pointer_candidate() && state.holding(now));
    state.pointer_state(false, false);
    assert!(!state.view.hold_available && !state.holding(now));
    state.pointer_state(true, true);
    state.receive_touchpad(1, finger(), 0, 10, 10, now + at(10));
    assert!(!state.pointer_candidate() && !state.holding(now + at(10)));
    state.receive_touchpad(1, Some(Frame::default()), 0, 20, 20, now + at(20));
    state.receive_touchpad(1, finger(), 0, 30, 30, now + at(30));
    assert!(state.holding(now + at(30)));
}

#[test]
fn queued_reports_ten_ms_apart_keep_the_hold_until_real_silence() {
    let now = Instant::now();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.cursor.left.travel = 0;
    let mut state = Runtime::default();
    state.configure(settings, true);
    state.pointer_state(true, true);
    // Both reports spent 245 ms queued. The second arrives 255 ms after
    // the first was generated, but only 10 ms after it was received.
    state.receive_touchpad(1, Some(touch(0.02, 0.75)), 0, 100, 345, now);
    assert!(state.holding(now));
    assert!(state.receive_touchpad(1, Some(touch(0.02, 0.65)), 0, 110, 355, now + at(10)));
    assert!(state.holding(now + at(14)));
    state.input_tick(now + at(15), 360);
    assert!(!state.holding(now + at(15)));
    state.input_tick(now + at(260), 605);
    assert!(state.view.touches.is_empty());
    assert!(!state.receive_touchpad(1, Some(touch(0.02, 0.55)), 0, 606, 606, now + at(261)));
}

#[test]
fn stale_pointer_input_does_not_cancel_an_edge_with_hold_disabled() {
    let now = Instant::now();
    for (x, action) in [(0.02, Action::Volume), (0.98, Action::Brightness)] {
        let mut settings = Settings { hold: true, ..Settings::default() };
        settings.cursor.left.enabled = action != Action::Volume;
        settings.cursor.right.enabled = action != Action::Brightness;
        let mut state = Runtime::default();
        state.configure(settings, true);
        state.pointer_state(true, true);
        state.receive_touchpad(1, Some(touch(x, 0.75)), 0, 100, 349, now);
        let later = now + at(11);
        assert!(state.receive_touchpad(1, Some(touch(x, 0.65)), 0, 110, 360, later));
        assert!(!state.holding(later));
        let ticket = state.delivery.next(later).unwrap();
        assert_eq!(ticket.action, action);
        assert_eq!(state.target(ticket, 50, false, later), Some(56));
    }
}

#[test]
fn stale_new_contact_preserves_a_pending_write_from_a_clean_lift() {
    let now = Instant::now();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.cursor.right.travel = 0;
    let mut state = Runtime::default();
    state.configure(settings, true);
    state.pointer_state(true, true);
    state.receive_touchpad(1, Some(touch(0.02, 0.75)), 0, 100, 340, now);
    assert!(state.receive_touchpad(1, Some(touch(0.02, 0.65)), 0, 110, 350, now + at(10)));
    state.receive_touchpad(1, Some(Frame::default()), 0, 111, 351, now + at(11));
    let ticket = state.delivery.next(now + at(12)).unwrap();
    assert_eq!(state.target(ticket, 50, false, now + at(12)), Some(56));
    state.receive_touchpad(1, Some(touch(0.98, 0.75)), 0, 120, 370, now + at(30));
    assert!(!state.holding(now + at(30)));
    assert!(state.can_write(ticket, now + at(30)));
}

#[test]
fn queued_first_contact_expires_at_250_ms_even_across_tick_rollover() {
    let now = Instant::now();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.cursor.left.travel = 0;
    for live in [false, true] {
        for age in [249, 250, 300] {
            let mut state = Runtime::default();
            state.configure(settings, live);
            state.pointer_state(true, live);
            let finger = || Some(touch(0.02, 0.75));
            let tick = 100_u32;
            state.receive_touchpad(1, finger(), 0, tick.wrapping_sub(age), tick, now);
            assert_eq!(state.snapshot(now).hold_ready, age < 250);
            assert_eq!(state.holding(now), live && age < 250);
            assert!(!state.snapshot(now + at(1)).hold_ready);
            state.receive_touchpad(1, finger(), 0, 110, 110, now + at(10));
            assert!(!state.snapshot(now + at(10)).hold_ready);
            // A delayed lift still clears the interrupted contact.
            state.receive_touchpad(1, Some(Frame::default()), 0, 111, 411, now + at(311));
            state.receive_touchpad(1, finger(), 0, 412, 412, now + at(312));
            assert!(state.snapshot(now + at(312)).hold_ready);
        }
    }
}

#[test]
fn queue_time_counts_toward_the_delay_and_cannot_extend_a_hold() {
    let now = Instant::now();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.cursor.right.travel = 0;
    settings.cursor.right.delay_ms = 100;
    let mut state = Runtime::default();
    state.configure(settings, true);
    state.pointer_state(true, true);
    let finger = || Some(touch(0.98, 0.6));
    state.receive_touchpad(1, finger(), 0, 100, 175, now);
    assert!(!state.holding(now + at(24)));
    assert!(state.holding(now + at(25)));
    // The second report was generated 10 ms after the first, then queued.
    state.receive_touchpad(1, finger(), 0, 110, 335, now + at(160));
    assert!(state.holding(now + at(184)));
    assert!(!state.holding(now + at(185)));
}

#[test]
fn contact_hold_is_per_side_and_never_advances_a_level() {
    let now = Instant::now();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.cursor.left.travel = 0;
    settings.cursor.right.enabled = false;
    let mut state = Runtime::default();
    state.configure(settings, true);
    state.pointer_state(true, true);
    for x in [0.5, 0.98, 0.02] {
        assert!(!state.receive(Ok(touch(x, 0.75)), now));
        assert_eq!(state.holding(now), x == 0.02);
        assert!(state.delivery.next(now).is_none());
        assert!(!state.receive(Ok(Frame::default()), now));
        assert!(!state.holding(now));
    }
    state.receive(Ok(touch(0.98, 0.75)), now);
    assert!(state.receive(Ok(touch(0.98, 0.65)), now));
    assert!(!state.snapshot(now).hold_ready);
}

#[test]
fn delay_starts_at_vertical_threshold_and_does_not_restart_on_reversal() {
    let now = Instant::now();
    let mut state = Runtime::default();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.cursor.left.travel = 2;
    settings.cursor.left.delay_ms = 100;
    state.configure(settings, true);
    state.pointer_state(true, true);
    for (ms, x, y) in
        [(0, 0.02, 0.75), (10, 0.04, 0.73), (20, 0.02, 0.73001), (30, 0.02, 0.73), (40, 0.02, 0.75)]
    {
        assert!(!state.receive(Ok(touch(x, y)), now + at(ms)));
    }
    assert!(!state.holding(now + at(129)));
    assert!(state.snapshot(now + at(130)).hold_ready);
    assert!(state.delivery.next(now + at(130)).is_none());
    assert!(state.receive(Ok(touch(0.02, 0.65)), now + at(140)));
    assert!(state.holding(now + at(140)));
}

#[test]
fn maximum_delay_requires_fresh_reports_even_after_swipe_activation() {
    let now = Instant::now();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.cursor.right.travel = 20;
    settings.cursor.right.delay_ms = 500;
    let mut state = Runtime::default();
    state.configure(settings, true);
    state.pointer_state(true, true);
    state.receive(Ok(touch(0.98, 0.25)), now);
    assert!(state.receive(Ok(touch(0.98, 0.35)), now + at(10)));
    for ms in [30, 230, 430] {
        state.receive(Ok(touch(0.98, 0.45)), now + at(ms));
    }
    assert!(!state.holding(now + at(529)));
    assert!(state.holding(now + at(530)));
    assert!(!state.holding(now + at(680)));
    state.receive(Ok(touch(0.98, 0.55)), now + at(690));
    assert!(!state.holding(now + at(690)));
}

#[test]
fn an_interrupted_contact_cannot_rearm_a_pending_hold_until_lift() {
    let now = Instant::now();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.cursor.left.travel = 0;
    settings.cursor.left.delay_ms = 25;
    for cause in ["escape", "click", "split", "pad", "drift", "gap"] {
        let mut state = Runtime::default();
        state.configure(settings, true);
        state.pointer_state(true, true);
        let finger = || touch(0.02, 0.75);
        state.receive_touchpad(1, Some(finger()), 0, 0, 0, now);
        assert!(state.hold_deadline.is_some());
        let later = now + at(10);
        match cause {
            "escape" => state.key(true, 10),
            "click" => {
                state.receive(Ok(Frame { blocked: true, ..finger() }), later);
            }
            "split" => {
                state.receive_report(None, 0, 10, later);
            }
            "pad" => {
                state.receive_touchpad(2, Some(finger()), 0, 10, 10, later);
            }
            "drift" => {
                state.receive(Ok(touch(0.5, 0.74)), later);
            }
            "gap" => {
                state.receive_touchpad(1, Some(finger()), 0, 250, 250, later);
            }
            _ => unreachable!(),
        }
        state.receive(Ok(finger()), now + at(30));
        assert!(!state.holding(now + at(60)), "{cause}");
        state.receive(Ok(Frame::default()), now + at(70));
        state.receive(Ok(finger()), now + at(80));
        assert!(!state.holding(now + at(104)), "{cause}");
        assert!(state.holding(now + at(105)), "{cause}");
    }
}

#[test]
fn preview_reports_the_draft_hold_without_isolation_or_a_live_hook() {
    let now = Instant::now();
    let mut state = Runtime::default();
    let mut draft = Settings { hold: true, ..Settings::default() };
    draft.cursor.left.travel = 0;
    state.preview_settings(Some(draft)).unwrap();
    state.receive(Ok(touch(0.02, 0.75)), now);
    assert!(state.snapshot(now).hold_ready);
    assert!(!state.holding(now));
    draft.cursor.left.travel = 10;
    state.preview_settings(Some(draft)).unwrap();
    state.receive(Ok(touch(0.02, 0.55)), now);
    assert!(!state.snapshot(now).hold_ready);
    state.receive(Ok(Frame::default()), now);
    state.receive(Ok(touch(0.02, 0.75)), now);
    state.receive(Ok(touch(0.02, 0.70)), now);
    assert!(!state.snapshot(now).hold_ready);
    state.receive(Ok(touch(0.02, 0.65)), now);
    assert!(state.snapshot(now).hold_ready);
    assert!(!state.holding(now) && state.delivery.next(now).is_none());
    state.preview_settings(None).unwrap();
    assert!(!state.snapshot(now).hold_ready);
    assert_eq!(state.view.settings, Settings::default());
}

#[test]
fn holds_respect_split_assignments_and_wait_for_corner_direction() {
    let now = Instant::now();
    let mut settings = Settings { hold: true, ..Settings::default() };
    settings.left.action = Action::Off;
    settings.cursor.right.enabled = false;
    settings.cursor.left.travel = 0;
    assert!(!settings.needs_pointer_hook());
    settings.zones.lower_left = Action::Volume;
    assert!(settings.needs_pointer_hook());
    let mut state = Runtime::default();
    state.configure(settings, true);
    state.pointer_state(true, true);
    state.receive(Ok(touch(0.03, 0.2)), now);
    assert!(!state.holding(now));
    state.receive(Ok(Frame::default()), now);
    state.receive(Ok(touch(0.03, 0.8)), now);
    assert!(state.holding(now));
    state.receive(Ok(Frame::default()), now);
    settings.zones.bottom = Binding::Media(Media::Mute);
    settings.zones.corners = true;
    for horizontal in [false, true] {
        settings.cursor.horizontal = horizontal;
        state.configure(settings, true);
        state.receive(Ok(touch(0.03, 0.95)), now);
        assert!(!state.holding(now));
        state.receive(Ok(touch(0.10, 0.95)), now);
        assert_eq!(state.holding(now), horizontal);
        state.receive(Ok(Frame::default()), now);
        state.receive(Ok(touch(0.03, 0.95)), now);
        state.receive(Ok(touch(0.03, 0.85)), now);
        assert!(state.holding(now));
        state.receive(Ok(Frame::default()), now);
    }
    settings.cursor.left.enabled = false;
    assert!(settings.needs_pointer_hook());
    settings.cursor.horizontal = false;
    assert!(!settings.needs_pointer_hook());
}

#[test]
fn split_reports_publish_only_complete_sets_and_immediately_stop_live_output() {
    let start = Instant::now();
    for count in 2..=5u32 {
        let mut state = live_swipe(start);
        state.pointer_state(true, true);
        state.view.settings.hold = true;
        assert!(state.holding(start));
        let ticket = state.delivery.next(start).unwrap();
        assert_eq!(state.target(ticket, 50, false, start), Some(56));
        for cycle in 0..3u32 {
            let previous = serde_json::to_value(&state.view.touches).unwrap();
            for part in 1..count {
                let ms = cycle * 10 + part;
                let now = start + at(ms.into());
                assert!(!state.receive_report(None, 0, ms, now));
                assert_eq!(serde_json::to_value(&state.view.touches).unwrap(), previous);
                assert!(state.view.edge.is_none() && !state.holding(now));
                assert!(state.indicator(now).is_none());
                assert!(!state.can_write(ticket, now));
            }
            let ms = cycle * 10 + count;
            let frame = Frame {
                blocked: true,
                touches: (0..count)
                    .map(|id| Touch { id, x: id as f32 * 0.15, y: 0.5 + cycle as f32 * 0.05 })
                    .collect(),
            };
            assert!(!state.receive_report(Some(frame), 0, ms, start + at(ms.into())));
            assert_eq!(state.view.touches.len(), count as usize);
            let rendered = serde_json::to_value(&state.view.touches).unwrap();
            for id in 0..count {
                assert_eq!(rendered[id as usize]["id"], id);
            }
        }
        assert!(!state.receive(Ok(touch(0.02, 0.4)), start + at(32)));
        assert!(!state.receive(Ok(touch(0.02, 0.1)), start + at(33)));
        assert!(state.delivery.next(start + at(33)).is_none());
        state.receive(Ok(Frame::default()), start + at(34));
        assert!(state.view.touches.is_empty());
        state.receive(Ok(touch(0.02, 0.75)), start + at(35));
        assert!(state.receive(Ok(touch(0.02, 0.25)), start + at(36)));
    }
}

#[test]
fn partial_reports_cannot_keep_stale_dots_alive_or_cancel_a_new_session() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    state.receive_report(None, 0, 249, now + at(249));
    assert_eq!(state.view.touches.len(), 1);
    state.receive_report(None, 0, 250, now + at(250));
    assert!(state.view.touches.is_empty());
    state.signals.notify(Event::Display);
    state.receive(Ok(Frame::default()), now + at(251));
    state.receive(Ok(touch(0.02, 0.75)), now + at(252));
    assert!(state.receive(Ok(touch(0.02, 0.25)), now + at(253)));
    assert!(!state.receive_report(None, 0, 254, now + at(254)));
    assert_eq!(state.view.edge, Some(Edge::Left));
    assert!(state.delivery.next(now + at(254)).is_some());
}

#[test]
fn missing_lift_releases_even_if_output_is_blocked() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    state.view.settings.hold = true;
    state.pointer_state(true, true);
    let ticket = state.delivery.next(now).unwrap();
    assert_eq!(state.target(ticket, 50, false, now), Some(56));
    assert!(state.holding(now + at(249)));
    assert!(!state.holding(now + at(250)));
    assert!(!state.can_write(ticket, now + at(250)));
    state.complete(ticket, Outcome::Level { value: 56, observed_mute: Some(false) }, now + at(251));
    assert_eq!(state.view.volume, None);
    assert_eq!(state.view.edge, None);
    assert!(!state.receive(Ok(touch(0.02, 0.2)), now + at(252)));
    state.receive(Ok(Frame::default()), now + at(253));
    state.receive(Ok(touch(0.02, 0.75)), now + at(254));
    assert!(state.receive(Ok(touch(0.02, 0.25)), now + at(255)));
}

#[test]
fn quiet_period_blocks_only_new_contacts_until_lift() {
    for (interval, elapsed, allowed) in [(0, 0, true), (350, 349, false), (350, 350, true), (350, 351, true)]
    {
        let start = Instant::now();
        let mut state = Runtime::default();
        state.configure(Settings { typing_ms: interval, ..Settings::default() }, true);
        let key = u32::MAX - 100;
        let down = key.wrapping_add(elapsed);
        state.key(false, key);
        // A delayed message pump drains both events at the same processing time.
        let now = start + at(1000);
        state.receive_report(Some(touch(0.02, 0.75)), 0, down, now);
        state.key(false, down);
        assert_eq!(state.receive_report(Some(touch(0.02, 0.25)), 0, down + 50, now + at(50)), allowed);
        if !allowed {
            for offset in [200u32, 351] {
                assert!(!state.receive_report(
                    Some(touch(0.02, 0.15)),
                    0,
                    down + offset,
                    now + at(offset.into())
                ));
                assert!(matches!(state.gesture, Gesture::Ignored(Cancel::Typing)));
            }
            state.receive_report(Some(Frame::default()), 0, down + 401, now + at(401));
            state.receive_report(Some(touch(0.02, 0.75)), 0, down + 402, now + at(402));
            assert!(state.receive_report(Some(touch(0.02, 0.25)), 0, down + 403, now + at(403)));
        }
    }
}

#[test]
fn indicator_reconciles_requested_level_and_device_feedback() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    let ticket = state.delivery.next(now).unwrap();
    assert_eq!(state.target(ticket, 50, true, now), Some(56));
    assert_eq!(state.indicator(now), Some(Indicator::pending(Action::Volume, 56, true)));
    state.complete(ticket, Outcome::Level { value: 55, observed_mute: Some(true) }, now);
    assert_eq!(state.view.volume, Some(55));
    assert!(state.view.muted);
    assert_eq!(state.indicator(now), Some(Indicator::confirmed(Action::Volume, Some((55, true)))));
    assert!(state.indicator(now + at(1200)).is_none());
    state.configure(Settings::default(), false);
    assert!(!state.view.muted);
    assert!(state.indicator(now).is_none());
}

#[test]
fn a_missing_mute_sample_does_not_discard_the_reported_level() {
    let now = Instant::now();
    let mut state = live_swipe(now);
    let ticket = state.delivery.next(now).unwrap();
    assert_eq!(state.target(ticket, 50, true, now), Some(56));
    state.complete(ticket, Outcome::Level { value: 55, observed_mute: None }, now);
    assert_eq!(state.view.volume, Some(55));
    assert!(!state.view.muted);
    assert!(state.view.error.is_none());
    assert!(state.delivery.next(now).is_none());
}

#[test]
fn missing_panel_does_not_disable_volume() {
    let now = Instant::now();
    let mut state = Runtime::default();
    state.configure(Settings::default(), true);
    state.receive(Ok(touch(0.98, 0.75)), now);
    state.receive(Ok(touch(0.98, 0.25)), now);
    let ticket = state.delivery.next(now).unwrap();
    state.complete(ticket, Outcome::Failed, now);
    assert!(state.view.error.is_some());
    state.receive(Ok(Frame::default()), now);
    state.receive(Ok(touch(0.02, 0.75)), now);
    state.receive(Ok(touch(0.02, 0.25)), now);
    let mut volume = 50;
    deliver(&mut state, now, Action::Volume, &mut volume);
    assert_eq!(volume, 80);
    assert!(state.view.error.is_none());
}
