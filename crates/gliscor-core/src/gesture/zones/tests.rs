use super::*;
use crate::gesture::{Cancel, Frame, Gesture};

fn point(x: f32, y: f32) -> Frame {
    Frame { touches: vec![Touch { id: 1, x, y }], blocked: false }
}

fn trial() -> ZonePreview {
    ZonePreview::new(
        Settings::default(),
        Zones {
            top: Binding::Level(Action::Brightness),
            bottom: Binding::Level(Action::Volume),
            lower_left: Action::Brightness,
            lower_right: Action::Volume,
            corners: true,
        },
    )
}

fn send(g: &mut Gesture, map: &mut ZonePreview, frame: Frame, ms: u32) -> Option<(Action, i32)> {
    g.advance_zones(&frame, Settings::default(), map, ms)
}

#[test]
fn track_steps_ignore_report_rate_and_consume_partial_travel_on_reversal() {
    for y in [0.04, 0.96] {
        for reports in [1, 2, 20] {
            let tracks = Binding::Media(Media::Tracks);
            let options = Zones { top: tracks, bottom: tracks, ..Zones::default() };
            let mut map = ZonePreview::new(Settings::default(), options);
            let mut g = Gesture::Idle;
            for i in 0..=reports {
                let x = 0.30 + 0.39 * i as f32 / reports as f32;
                assert_eq!(send(&mut g, &mut map, point(x, y), i), None);
            }
            // Two steps end at 0.62. Returning through 0.62 must not undo one.
            let next = Some(MediaPreview { command: Command::Next, count: 2 });
            assert_eq!(map.media, next);
            for x in [0.62, 0.619, 0.4601] {
                assert_eq!(send(&mut g, &mut map, point(x, y), 30), None);
                assert_eq!(map.media, next);
            }
            for (x, count) in [(0.46, 1), (0.14, 3)] {
                assert_eq!(send(&mut g, &mut map, point(x, y), 40), None);
                assert_eq!(map.media, Some(MediaPreview { command: Command::Previous, count }));
            }
            send(&mut g, &mut map, Frame::default(), 50);
            assert_eq!(map.media.unwrap().count, 3);
            send(&mut g, &mut map, point(0.50, y), 60);
            assert!(map.media.is_none());
        }
    }
}

#[test]
fn toggle_swipes_fire_once_until_lift_even_after_reversing() {
    for (binding, command) in [(Media::PlayPause, Command::PlayPause), (Media::Mute, Command::Mute)] {
        let options = Zones { top: Binding::Media(binding), ..Zones::default() };
        let mut map = ZonePreview::new(Settings::default(), options);
        let mut g = Gesture::Idle;
        for sign in [1.0, -1.0] {
            for dx in [0.0, 0.1599] {
                assert_eq!(send(&mut g, &mut map, point(0.5 + sign * dx, 0.05), 0), None);
                assert!(map.media.is_none());
            }
            assert_eq!(send(&mut g, &mut map, point(0.5 + sign * 0.16, 0.05), 10), None);
            assert_eq!(map.media.take(), Some(MediaPreview { command, count: 1 }));
            for x in [0.82, 0.50, 0.18, 0.18] {
                assert_eq!(send(&mut g, &mut map, point(x, 0.05), 700), None);
                assert!(map.media.is_none());
            }
            send(&mut g, &mut map, Frame::default(), 720);
            assert!(map.media.is_none());
        }
    }
}

#[test]
fn seek_uses_the_first_full_step_in_either_direction_until_lift() {
    let options = Zones { top: Binding::Media(Media::Seek), ..Zones::default() };
    let mut map = ZonePreview::new(Settings::default(), options);
    let mut g = Gesture::Idle;
    for (x, command) in [(0.34, Command::SeekBack), (0.66, Command::SeekForward)] {
        send(&mut g, &mut map, point(0.5, 0.05), 0);
        send(&mut g, &mut map, point(x, 0.05), 10);
        let expected = Some(MediaPreview { command, count: 1 });
        assert_eq!(map.pending, expected);
        send(&mut g, &mut map, point(1.0 - x, 0.05), 30);
        assert_eq!(map.pending, None);
        assert_eq!(map.media, expected);
        send(&mut g, &mut map, Frame::default(), 40);
        assert_eq!(map.pending, None);
    }
}

#[test]
fn media_bindings_are_only_valid_on_horizontal_strips() {
    for (name, media) in [
        ("tracks", Media::Tracks),
        ("play_pause", Media::PlayPause),
        ("mute", Media::Mute),
        ("seek", Media::Seek),
    ] {
        let mut value = serde_json::to_value(Zones::default()).unwrap();
        value["top"] = serde_json::json!(name);
        let options: Zones = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(options.top, Binding::Media(media));
        assert_eq!(serde_json::to_value(options).unwrap(), value);
        value["lower_left"] = serde_json::json!(name);
        assert!(serde_json::from_value::<Zones>(value).is_err());
        let mut saved = serde_json::to_value(Settings::default()).unwrap();
        saved["left"]["action"] = serde_json::json!(name);
        assert!(serde_json::from_value::<Settings>(saved).is_err());
    }
    for invalid in ["null", "0", r#""""#, r#""other""#, r#""shortcut""#] {
        assert!(serde_json::from_str::<Binding>(invalid).is_err());
    }
}

#[test]
fn each_corner_waits_for_a_dominant_axis_and_keeps_the_original_anchor() {
    for (x, dx, side, upper, lower) in [
        (0.04, 0.16, Strip::Left, Action::Volume, Action::Brightness),
        (0.96, -0.16, Strip::Right, Action::Brightness, Action::Volume),
    ] {
        for (y, dy, end, horizontal_action, vertical_action) in [
            (0.04, 0.16, Strip::Top, Action::Brightness, upper),
            (0.96, -0.16, Strip::Bottom, Action::Volume, lower),
        ] {
            for horizontal in [false, true] {
                let mut map = trial();
                let mut g = Gesture::Idle;
                assert_eq!(send(&mut g, &mut map, point(x, y), 0), None);
                assert_eq!(send(&mut g, &mut map, point(x + dx * 0.3, y + dy * 0.3), 30), None);
                assert!(matches!(g, Gesture::Choosing { .. }));
                assert!(map.active.is_none());
                let next = if horizontal { point(x + dx, y) } else { point(x, y + dy) };
                let change = send(&mut g, &mut map, next, 60);
                let active = map.regions[map.active.unwrap()];
                assert_eq!(active.strip, if horizontal { end } else { side });
                let travel = if horizontal { dx } else { -dy };
                let action = if horizontal { horizontal_action } else { vertical_action };
                let delta = if travel > 0.0 { 10 } else { -10 };
                assert_eq!(change, Some((action, delta)));
                assert_eq!(send(&mut g, &mut map, Frame::default(), 80), None);
                assert!(map.corner.is_none() && map.active.is_none());
            }
        }
    }
}

#[test]
fn ties_short_slides_and_center_starts_cannot_pick_up_an_action() {
    for path in [
        [(0.04, 0.04), (0.10, 0.10), (0.11, 0.11)],
        [(0.04, 0.04), (0.065, 0.04), (0.04, 0.04)],
        [(0.5, 0.5), (0.5, 0.01), (0.8, 0.01)],
        [(0.1201, 0.1201), (0.02, 0.05), (0.02, 0.8)],
    ] {
        let mut map = trial();
        let mut g = Gesture::Idle;
        for (x, y) in path {
            assert_eq!(send(&mut g, &mut map, point(x, y), 50), None);
            assert!(map.active.is_none());
        }
        assert_eq!(send(&mut g, &mut map, Frame::default(), 100), None);
        assert!(map.corner.is_none());
    }
}

#[test]
fn exact_horizontal_boundaries_are_inclusive_and_motion_cannot_switch_strips() {
    for (y, action) in [(0.12, Action::Brightness), (0.88, Action::Volume)] {
        let mut map = trial();
        let mut g = Gesture::Idle;
        send(&mut g, &mut map, point(0.5, y), 0);
        assert_eq!(send(&mut g, &mut map, point(0.34, y), 20), Some((action, -10)));
        assert_eq!(send(&mut g, &mut map, point(0.02, 0.5), 50), None);
        assert!(matches!(g, Gesture::Ignored(Cancel::Drift)));
        assert_eq!(send(&mut g, &mut map, point(0.02, 0.75), 60), None);
    }
}

#[test]
fn midpoint_belongs_to_lower_segment_and_crossing_keeps_the_original_action() {
    for (x, upper, lower) in
        [(0.12, Action::Volume, Action::Brightness), (0.88, Action::Brightness, Action::Volume)]
    {
        for (y, travel, segment, expected) in
            [(0.5, 0.16, Segment::Lower, (lower, 10)), (0.4999, -0.16, Segment::Upper, (upper, -10))]
        {
            let mut map = trial();
            let mut g = Gesture::Idle;
            send(&mut g, &mut map, point(x, y), 0);
            let index = map.active.unwrap();
            assert_eq!(map.regions[index].segment, segment);
            assert_eq!(send(&mut g, &mut map, point(x, y - travel), 30), Some(expected));
            assert_eq!(map.active, Some(index));
        }
    }
}

#[test]
fn corner_tap_waits_for_lift_and_hold_latches_even_across_clock_wrap() {
    let mut map = trial();
    let mut g = Gesture::Idle;
    for (length, expected) in
        [(220, Some(CornerKind::Tap)), (221, None), (499, None), (500, Some(CornerKind::Hold))]
    {
        send(&mut g, &mut map, point(0.05, 0.04), 0);
        assert!(map.corner.is_none());
        send(&mut g, &mut map, Frame::default(), length);
        assert_eq!(map.corner.map(|c| c.kind), expected);
    }
    let start = u32::MAX - 20;
    for ms in [0, 150, 300, 499, 500] {
        assert_eq!(send(&mut g, &mut map, point(0.05, 0.04), start.wrapping_add(ms)), None);
        assert_eq!(map.corner.is_some(), ms == 500);
    }
    assert_eq!(map.corner.take().unwrap().kind, CornerKind::Hold);
    assert_eq!(send(&mut g, &mut map, point(0.05, 0.04), 700), None);
    assert_eq!(send(&mut g, &mut map, point(0.05, 0.70), 770), None);
    send(&mut g, &mut map, Frame::default(), 790);
    assert!(map.corner.is_none());
}

#[test]
fn corner_labels_use_the_intersection_and_clear_on_contact_replacement() {
    for (x, side) in [(0.12, Strip::Left), (0.88, Strip::Right)] {
        for (y, end) in [(0.12, Strip::Top), (0.88, Strip::Bottom)] {
            let mut map = trial();
            let mut g = Gesture::Idle;
            send(&mut g, &mut map, point(x, y), 0);
            assert!(map.media.is_none());
            send(&mut g, &mut map, Frame::default(), 200);
            assert_eq!(map.corner, Some(Corner { side, end, kind: CornerKind::Tap }));
            assert_eq!(map.media, Some(MediaPreview { command: Command::PlayPause, count: 1 }));
            send(&mut g, &mut map, point(x, y), 250);
            assert!(map.corner.is_none() && map.media.is_none());
            send(&mut g, &mut map, point(x, y), 750);
            assert_eq!(map.corner, Some(Corner { side, end, kind: CornerKind::Hold }));
            assert_eq!(map.media, Some(MediaPreview { command: Command::Mute, count: 1 }));
            let mut replacement = point(x, y);
            replacement.touches[0].id = 2;
            assert_eq!(send(&mut g, &mut map, replacement, 770), None);
            assert!(matches!(g, Gesture::Ignored(Cancel::ChangedContact)));
            assert!(map.corner.is_none() && map.media.is_none());
        }
    }
}

#[test]
fn a_selected_slide_cannot_turn_into_a_hold_or_switch_axes_on_return() {
    for horizontal in [false, true] {
        let mut g = Gesture::Idle;
        let mut map = trial();
        send(&mut g, &mut map, point(0.03, 0.03), 0);
        let (along, across, action, delta) = if horizontal {
            (point(0.19, 0.03), point(0.03, 0.19), Action::Brightness, 10)
        } else {
            (point(0.03, 0.19), point(0.19, 0.03), Action::Volume, -10)
        };
        assert_eq!(send(&mut g, &mut map, along, 70), Some((action, delta)));
        let selected = map.active;
        assert_eq!(send(&mut g, &mut map, point(0.03, 0.03), 120), Some((action, -delta)));
        assert_eq!(map.active, selected);
        assert!(g.take_hold(620).is_none());
        assert_eq!(send(&mut g, &mut map, across, 650), None);
        assert!(matches!(g, Gesture::Ignored(Cancel::Drift)));
        send(&mut g, &mut map, Frame::default(), 680);
        assert!(map.active.is_none() && map.corner.is_none());
    }
}

#[test]
fn inactive_strips_cannot_compete_and_corner_diagnostics_are_opt_in() {
    let mut settings = Settings::default();
    settings.left.action = Action::Off;
    let options = Zones { top: Binding::Level(Action::Brightness), ..Zones::default() };
    let mut map = ZonePreview::new(settings, options);
    let mut g = Gesture::Idle;
    send(&mut g, &mut map, point(0.03, 0.04), 0);
    assert_eq!(map.regions[map.active.unwrap()].strip, Strip::Top);
    assert_eq!(send(&mut g, &mut map, point(0.19, 0.04), 40), Some((Action::Brightness, 10)));
    send(&mut g, &mut map, Frame::default(), 50);
    for duration in [100, 500] {
        send(&mut g, &mut map, point(0.97, 0.04), 0);
        assert!(matches!(g, Gesture::Choosing { .. }));
        send(&mut g, &mut map, Frame::default(), duration);
        assert!(map.corner.is_none());
    }
}

#[test]
fn serialized_map_matches_the_recognizer_for_asymmetric_drafts() {
    let mut settings = Settings::default();
    settings.left.width = 6;
    settings.right.width = 22;
    let mut map = ZonePreview::new(settings, Zones { lower_right: Action::Volume, ..Zones::default() });
    let mut g = Gesture::Idle;
    send(&mut g, &mut map, point(0.78, 0.5), 0);
    let json = serde_json::to_value(&map).unwrap();
    assert_eq!(json["regions"][0]["width"], 6);
    let active = &json["regions"][json["active"].as_u64().unwrap() as usize];
    assert_eq!(
        active,
        &serde_json::json!({
            "strip": "right", "segment": "lower", "axis": "vertical",
            "x": 78, "y": 50, "width": 22, "height": 50,
            "tuning": { "action": "volume", "width": 22, "sensitivity": 3, "reverse": false }
        })
    );
    for invalid in [
        "",
        "null",
        "{}",
        r#"{"top":"volume","bottom":"off","lower_left":"off","lower_right":"off","corners":true,"live":true}"#,
    ] {
        assert!(serde_json::from_str::<Zones>(invalid).is_err());
    }
}

#[test]
fn click_extra_finger_or_changed_contact_cancels_both_candidates_until_lift() {
    let mut multi = point(0.03, 0.05);
    multi.touches.push(Touch { id: 2, x: 0.6, y: 0.6 });
    let mut other = point(0.03, 0.05);
    other.touches[0].id = 2;
    for frame in [Frame { blocked: true, ..Frame::default() }, multi, other] {
        let mut map = trial();
        let mut g = Gesture::Idle;
        send(&mut g, &mut map, point(0.03, 0.05), 0);
        assert_eq!(send(&mut g, &mut map, frame, 40), None);
        assert!(matches!(g, Gesture::Ignored(_)));
        assert_eq!(send(&mut g, &mut map, point(0.45, 0.05), 60), None);
        send(&mut g, &mut map, Frame::default(), 80);
        assert!(map.corner.is_none() && map.active.is_none());
    }
}
