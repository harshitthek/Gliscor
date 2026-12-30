use super::*;
use crate::calibration::Calibration;
use crate::gesture::zones::{Binding, Command, CornerKind, Media, MediaPreview, Zones};
use crate::preview::LiveAction;

fn point(x: f32, y: f32) -> Frame {
    Frame { touches: vec![Touch { id: 0, x, y }], blocked: false }
}

fn levels(replay: &Replay) -> (Option<i32>, Option<i32>) {
    let view = replay.snapshot();
    (view.volume, view.brightness)
}

#[test]
fn a_swipe_returns_one_bounded_series_and_uses_the_selected_edge() {
    let defaults = Settings::default();
    for (side, tuning) in [(Edge::Left, defaults.left), (Edge::Right, defaults.right)] {
        let trial = swipe(side, tuning).unwrap();
        assert_eq!(trial.levels[0], 50);
        assert_eq!(trial.levels[30], 80);
        assert!(trial.levels.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!((trial.x - if side == Edge::Left { 0.06 } else { 0.94 }).abs() < 0.0001);
        assert!(serde_json::to_vec(&trial).unwrap().len() < 160);
        let reversed = swipe(side, EdgeSettings { reverse: true, ..tuning }).unwrap();
        assert_eq!(reversed.levels[0], 50);
        assert_eq!(reversed.levels[30], 20);
        assert!(reversed.levels.windows(2).all(|pair| pair[0] >= pair[1]));
    }
}

#[test]
fn each_replay_resets_the_meter_and_respects_swapped_and_reversed_tuning() {
    let mut edge = Settings::default().left;
    edge.action = Action::Brightness;
    edge.width = 22;
    edge.sensitivity = 5;
    assert_eq!(swipe(Edge::Left, edge).unwrap().levels[30], 100);
    edge.reverse = true;
    let trial = swipe(Edge::Left, edge).unwrap();
    assert_eq!(trial.levels[0], 50);
    assert_eq!(trial.levels[30], 0);
    assert_eq!(trial.x, 0.11);
}

#[test]
fn disabled_and_invalid_edges_cannot_start_a_trial() {
    let edge = Settings::default().right;
    for tuning in [
        EdgeSettings { action: Action::Off, ..edge },
        EdgeSettings { width: 5, ..edge },
        EdgeSettings { width: 23, ..edge },
        EdgeSettings { sensitivity: 0, ..edge },
        EdgeSettings { sensitivity: 6, ..edge },
    ] {
        assert!(swipe(Edge::Right, tuning).is_err());
    }
}

#[test]
fn only_the_start_position_selects_a_side() {
    for (x, expected) in
        [(0.04, (80, 50)), (0.12, (80, 50)), (0.50, (50, 50)), (0.88, (50, 80)), (0.96, (50, 80))]
    {
        let mut replay = Replay::new(Settings::default()).unwrap();
        replay.receive(1, 0, Some(point(x, 0.75)));
        replay.receive(1, 80, Some(point(x, 0.25)));
        replay.receive(1, 90, Some(Frame::default()));
        assert_eq!(levels(&replay), (Some(expected.0), Some(expected.1)), "x={x}");
        assert!(replay.snapshot().touches.is_empty());
        assert_eq!(replay.snapshot().edge, None);
        replay.receive(1, 91, Some(point(0.50, 0.75)));
        replay.receive(1, 92, Some(point(0.04, 0.75)));
        replay.receive(1, 93, Some(point(0.04, 0.25)));
        assert_eq!(levels(&replay), (Some(expected.0), Some(expected.1)));
    }
}

#[test]
fn replay_matches_the_shared_swipe_fixtures_on_both_edges() {
    #[derive(serde::Deserialize)]
    struct Trace {
        name: String,
        level: i32,
        path: Vec<f32>,
        expected: i32,
    }

    let cases: Vec<Trace> = serde_json::from_str(include_str!("../../../../tests-web/swipes.json")).unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        for (x, action) in [(0.04, Action::Volume), (0.96, Action::Brightness)] {
            let mut replay = Replay::new(Settings::default()).unwrap();
            *replay.view.level(action) = Some(case.level);
            for (index, &y) in case.path.iter().enumerate() {
                replay.receive(1, index as u32 * 100, Some(point(x, y)));
            }
            replay.receive(1, case.path.len() as u32 * 100, Some(Frame::default()));
            assert_eq!(*replay.view.level(action), Some(case.expected), "{}", case.name);
        }
    }
}

#[test]
fn a_surviving_finger_cannot_restart_after_a_split_or_full_multi_touch_frame() {
    let mut pair = point(0.96, 0.75);
    pair.touches.push(Touch { id: 1, x: 0.5, y: 0.5 });
    for multiple in [None, Some(pair)] {
        let mut replay = Replay::new(Settings::default()).unwrap();
        replay.receive(1, 0, Some(point(0.96, 0.75)));
        replay.receive(1, 10, multiple);
        assert_eq!(replay.snapshot().feedback, Some(Cancel::MultipleContacts.message()));
        replay.receive(1, 20, Some(point(0.96, 0.75)));
        replay.receive(1, 30, Some(point(0.96, 0.25)));
        assert_eq!(replay.snapshot().brightness, Some(50));
        replay.receive(1, 40, Some(Frame::default()));
        replay.receive(1, 50, Some(point(0.96, 0.75)));
        replay.receive(1, 60, Some(point(0.96, 0.25)));
        assert_eq!(replay.snapshot().brightness, Some(80));
    }
}

#[test]
fn foreign_empty_report_keeps_an_uninterrupted_swipe_active() {
    let mut replay = Replay::new(Settings::default()).unwrap();
    replay.receive(1, 0, Some(point(0.04, 0.75)));
    replay.receive(2, 40, Some(Frame::default()));
    replay.receive(1, 80, Some(point(0.04, 0.25)));
    assert_eq!(replay.snapshot().volume, Some(80));
    assert_eq!(replay.snapshot().edge, Some(Edge::Left));
    replay.receive(2, 329, Some(Frame::default()));
    assert_eq!(replay.snapshot().touches.len(), 1);
    replay.receive(2, 330, Some(Frame::default()));
    assert!(replay.snapshot().touches.is_empty());
}

#[test]
fn foreign_clicks_and_split_contacts_still_cancel_the_swipe() {
    for frame in [None, Some(Frame { blocked: true, ..Frame::default() })] {
        let mut replay = Replay::new(Settings::default()).unwrap();
        replay.receive(1, 0, Some(point(0.04, 0.75)));
        replay.receive(2, 10, frame);
        replay.receive(2, 20, Some(Frame::default()));
        replay.receive(1, 30, Some(point(0.04, 0.25)));
        assert_eq!(replay.snapshot().volume, Some(50));
        assert_eq!(replay.snapshot().edge, None);
    }
}

#[test]
fn overlapping_pads_need_distinct_lifts_even_after_timeout() {
    for order in [[1, 2, 3], [3, 1, 2], [2, 3, 1]] {
        let mut replay = Replay::new(Settings::default()).unwrap();
        replay.receive(1, 0, Some(point(0.04, 0.75)));
        replay.receive(2, 10, Some(point(0.50, 0.75)));
        replay.receive(3, 20, None);
        replay.tick(300);
        for pad in [order[0], order[1], order[1]] {
            replay.receive(pad, 310, Some(Frame::default()));
        }
        let last = order[2];
        replay.receive(last, 320, Some(point(0.04, 0.75)));
        replay.receive(last, 330, Some(point(0.04, 0.25)));
        assert_eq!(replay.snapshot().volume, Some(50));
        replay.receive(last, 340, Some(Frame::default()));
        replay.receive(last, 350, Some(point(0.04, 0.75)));
        replay.receive(last, 360, Some(point(0.04, 0.25)));
        assert_eq!(replay.snapshot().volume, Some(80));
    }
}

#[test]
fn rejected_frames_never_publish_invalid_contact_coordinates() {
    for invalid in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
        for blocked in [false, true] {
            let mut replay = Replay::new(Settings::default()).unwrap();
            let mut frame = point(0.04, invalid);
            frame.blocked = blocked;
            if !blocked {
                frame.touches.push(Touch { id: 1, x: 0.5, y: 0.5 });
            }
            replay.receive(1, 0, Some(frame));
            assert!(replay.snapshot().touches.is_empty());
            assert_eq!(levels(&replay), (Some(50), Some(50)));
            assert_eq!(replay.snapshot().edge, None);
            replay.receive(1, 10, Some(point(0.04, 0.75)));
            replay.receive(1, 20, Some(point(0.04, 0.25)));
            assert_eq!(levels(&replay), (Some(50), Some(50)));
        }
    }
}

#[test]
fn neither_another_pad_nor_a_click_can_supply_the_missing_lift() {
    let mut replay = Replay::new(Settings::default()).unwrap();
    replay.receive(1, 0, Some(point(0.04, 0.75)));
    replay.receive(2, 10, Some(point(0.04, 0.25)));
    replay.receive(2, 20, Some(Frame::default()));
    replay.receive(1, 30, Some(point(0.04, 0.75)));
    replay.receive(1, 40, Some(point(0.04, 0.25)));
    assert_eq!(replay.snapshot().volume, Some(50));
    replay.receive(1, 50, Some(Frame { blocked: true, ..Frame::default() }));
    replay.receive(1, 60, Some(point(0.04, 0.75)));
    replay.receive(1, 70, Some(point(0.04, 0.25)));
    assert_eq!(replay.snapshot().volume, Some(50));
    replay.receive(1, 80, Some(Frame::default()));
    replay.receive(2, 90, Some(point(0.04, 0.75)));
    replay.receive(2, 100, Some(point(0.04, 0.25)));
    assert_eq!(replay.snapshot().volume, Some(80));
}

#[test]
fn split_reports_keep_the_last_complete_contact_only_until_its_timeout() {
    let mut replay = Replay::new(Settings::default()).unwrap();
    replay.receive(1, 0, Some(point(0.04, 0.75)));
    for ms in [10, 100, 249] {
        replay.receive(1, ms, None);
        assert_eq!(replay.snapshot().touches.len(), 1);
        assert_eq!(replay.snapshot().touches[0].y, 0.75);
        assert_eq!(replay.snapshot().edge, None);
    }
    assert!(replay.tick(250));
    assert!(replay.snapshot().touches.is_empty());
    replay.receive(1, 251, Some(point(0.04, 0.25)));
    assert_eq!(replay.snapshot().volume, Some(50));
}

#[test]
fn a_timer_shows_a_fresh_corner_hold_between_reports_without_dispatching_it() {
    let zones = Zones { corners: true, top: Binding::Media(Media::Mute), ..Zones::default() };
    let start = u32::MAX - 300;
    for (last, fresh) in [(250, false), (251, true)] {
        let mut replay = Replay::new(Settings { zones, ..Settings::default() }).unwrap();
        for ms in [0, 150, last] {
            replay.receive(1, start.wrapping_add(ms), Some(point(0.04, 0.04)));
        }
        assert!(replay.tick(start.wrapping_add(499)));
        assert!(replay.snapshot().layout.as_ref().unwrap().corner.is_none());
        assert!(replay.tick(start.wrapping_add(500)));
        let layout = replay.snapshot().layout.as_ref().unwrap();
        assert_eq!(layout.corner.map(|c| c.kind), fresh.then_some(CornerKind::Hold));
        assert!(layout.pending.is_none());
        assert_eq!(replay.snapshot().feedback.is_none(), fresh);
        assert!(!replay.tick(start.wrapping_add(499)));
        assert_eq!(levels(&replay), (Some(50), Some(50)));
    }
}

#[test]
fn timeout_uses_elapsed_time_even_across_timestamp_wrap() {
    for (gap, expected) in [(249, 80), (250, 50), (251, 50)] {
        let mut replay = Replay::new(Settings::default()).unwrap();
        let start = u32::MAX - 100;
        replay.receive(1, start, Some(point(0.04, 0.75)));
        replay.receive(1, start.wrapping_add(gap), Some(point(0.04, 0.25)));
        assert_eq!(replay.snapshot().volume, Some(expected), "gap={gap}");
    }
}

#[test]
fn a_delayed_lift_after_expiry_cannot_arm_a_corner_or_a_new_swipe() {
    let zones = Zones { corners: true, top: Binding::Media(Media::Mute), ..Zones::default() };
    let mut replay = Replay::new(Settings { zones, ..Settings::default() }).unwrap();
    replay.receive(1, 0, Some(point(0.04, 0.04)));
    replay.tick(500);
    assert!(replay.snapshot().touches.is_empty());
    replay.receive(1, 100, Some(Frame::default()));
    assert!(replay.snapshot().layout.as_ref().unwrap().corner.is_none());
    replay.receive(1, 510, Some(point(0.04, 0.75)));
    replay.receive(1, 520, Some(point(0.04, 0.25)));
    assert_eq!(replay.snapshot().volume, Some(50));
}

#[test]
fn replay_ignores_desktop_preferences_and_never_emits_a_media_command() {
    let settings = Settings {
        startup: true,
        remember_live: true,
        indicator: true,
        hold: true,
        zones: Zones { top: Binding::Media(Media::PlayPause), ..Zones::default() },
        ..Settings::default()
    };
    let mut replay = Replay::new(settings).unwrap();
    replay.receive(1, 0, Some(point(0.4, 0.05)));
    replay.receive(1, 50, Some(point(0.7, 0.05)));
    let view = replay.snapshot();
    assert!(!view.live && !view.hold_available && !view.hold_ready);
    assert!(!view.settings.startup && !view.settings.remember_live);
    assert!(!view.settings.hold && !view.settings.indicator);
    assert_eq!(view.status, "Simulated Preview");
    let layout = view.layout.as_ref().unwrap();
    assert_eq!(layout.media, Some(MediaPreview { command: Command::PlayPause, count: 1 }));
    assert!(layout.pending.is_none());
    assert_eq!(levels(&replay), (Some(50), Some(50)));
}

#[test]
fn only_live_returns_level_work_instead_of_updating_the_preview_meter() {
    for live in [false, true] {
        let mut view = Snapshot { live, ..Snapshot::default() };
        let mut gesture = Gesture::Idle;
        assert!(view.advance(&mut gesture, point(0.04, 0.75), 0).is_none());
        let work = view.advance(&mut gesture, point(0.04, 0.25), 80);
        if live {
            assert!(matches!(work, Some(LiveAction::Level(Action::Volume, 30))));
            assert_eq!(view.volume, Some(50));
        } else {
            assert!(work.is_none());
            assert_eq!(view.volume, Some(80));
        }
    }
}

#[test]
fn a_media_step_is_visible_in_both_modes_but_only_dispatched_once_in_live() {
    for live in [false, true] {
        let zones = Zones { top: Binding::Media(Media::Tracks), ..Zones::default() };
        let layout = Some(ZonePreview::new(Settings::default(), zones));
        let mut view = Snapshot { layout, live, ..Snapshot::default() };
        let mut gesture = Gesture::Idle;
        assert!(view.advance(&mut gesture, point(0.25, 0.05), 0).is_none());
        let work = view.advance(&mut gesture, point(0.58, 0.05), 50);
        let expected = MediaPreview { command: Command::Next, count: 2 };
        assert_eq!(view.layout.as_ref().unwrap().media, Some(expected));
        if live {
            assert!(matches!(work, Some(LiveAction::Command(intent)) if intent == expected));
        } else {
            assert!(work.is_none());
        }
        assert!(view.advance(&mut gesture, point(0.58, 0.05), 60).is_none());
        assert!(view.advance(&mut gesture, Frame::default(), 70).is_none());
    }
}

#[test]
fn invalid_input_is_rejected_before_it_reaches_the_meter() {
    let mut settings = Settings::default();
    settings.left.sensitivity = 0;
    assert!(Replay::new(settings).is_err());
    let mut replay = Replay::new(Settings::default()).unwrap();
    replay.receive(1, 0, Some(point(0.04, 0.75)));
    replay.receive(1, 10, Some(point(f32::NAN, 0.25)));
    assert!(replay.snapshot().touches.is_empty());
    assert_eq!(replay.snapshot().feedback, Some(Cancel::InvalidPosition.message()));
    assert_eq!(levels(&replay), (Some(50), Some(50)));
}

#[test]
fn calibration_cannot_finish_a_stroke_on_a_second_pad() {
    let mut guide = Calibration::new(Edge::Left, false);
    assert!(!guide.bind_source(1));
    guide.receive(&point(0.04, 0.75), false);
    assert!(guide.bind_source(2));
    guide.receive(&point(0.04, 0.25), false);
    guide.receive(&Frame::default(), false);
    assert!(guide.samples.is_empty());
    guide.receive(&point(0.04, 0.75), false);
    guide.receive(&point(0.04, 0.25), false);
    guide.receive(&Frame::default(), false);
    assert_eq!(guide.samples.len(), 1);
}
