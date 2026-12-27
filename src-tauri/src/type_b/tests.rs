use super::Event::*;
use super::{Decoder, Event, Frame, SlotState, Step, TouchpadPreview, Update};
use crate::gesture::Settings;
use crate::replay::Replay;

const IDLE: SlotState = SlotState { tracking_id: -1, tool_type: 0, x: 0, y: 0 };
const DOWN: SlotState = SlotState { tracking_id: 0, ..IDLE };
const END: Event = Report { blocked: false };

fn pad() -> Decoder {
    let mut decoder = Decoder::new(2, (-100, 900), (500, 1500)).unwrap();
    assert!(decoder.confirm_idle(0, &[IDLE; 2], true));
    decoder
}

fn report(pad: &mut Decoder, events: &[Event]) -> Frame {
    for &event in events {
        assert!(matches!(pad.push(event), Update::Pending));
    }
    let Update::Complete(frame) = pad.push(Report { blocked: false }) else {
        panic!("expected a full report")
    };
    frame
}

#[test]
fn invalid_ranges_and_excessive_slot_counts_are_rejected() {
    for count in [0, 33, usize::MAX] {
        assert!(Decoder::new(count, (0, 1), (0, 1)).is_none());
    }
    for range in [(0, 0), (10, -7)] {
        assert!(Decoder::new(1, range, (0, 1)).is_none());
        assert!(Decoder::new(1, (0, 1), range).is_none());
    }
    let mut pad = Decoder::new(1, (i32::MIN, i32::MAX), (-10, 10)).unwrap();
    assert!(pad.confirm_idle(0, &[IDLE], true));
    let frame = report(&mut pad, &[TrackingId(0), X(i32::MIN), Y(10)]);
    assert_eq!((frame.touches[0].x, frame.touches[0].y), (0.0, 1.0));
}

#[test]
fn tracking_zero_and_omitted_axes_drive_the_existing_recognizer() {
    for (x, volume) in [(-40, 80), (400, 50)] {
        let mut pad = pad();
        let mut replay = Replay::new(Settings::default()).unwrap();
        let down = report(&mut pad, &[TrackingId(0), X(x), Y(1250)]);
        assert_eq!(down.touches[0].id, 0);
        replay.receive(1, 0, Some(down));
        replay.receive(1, 80, Some(report(&mut pad, &[Y(750)])));
        replay.receive(1, 90, Some(report(&mut pad, &[TrackingId(-1)])));
        assert_eq!(replay.snapshot().volume, Some(volume));
        assert_eq!(replay.snapshot().brightness, Some(50));
        assert!(replay.snapshot().touches.is_empty());
    }
}

#[test]
fn only_a_clean_lift_allows_a_new_swipe_with_an_unchanged_axis() {
    let mut pad = pad();
    assert!(!report(&mut pad, &[TrackingId(3), X(0), Y(800)]).blocked);
    assert!(report(&mut pad, &[TrackingId(-1), TrackingId(3), X(0), Y(750)]).blocked);
    assert!(report(&mut pad, &[TrackingId(-1)]).is_lift());
    let next = report(&mut pad, &[TrackingId(4), Y(800)]);
    assert!(!next.blocked);
    assert_eq!((next.touches[0].x, next.touches[0].y), (0.1, 0.3));
    assert!(report(&mut pad, &[TrackingId(-1)]).is_lift());
    let next = report(&mut pad, &[TrackingId(5), X(900)]);
    assert_eq!((next.touches[0].x, next.touches[0].y), (1.0, 0.3));
    assert!(report(&mut pad, &[TrackingId(7), X(0), Y(800)]).blocked);
}

#[test]
fn attach_and_recovery_use_the_queried_position_for_each_slot() {
    let mut pad = Decoder::new(2, (-100, 900), (500, 1500)).unwrap();
    let left = SlotState { x: -100, y: 1250, ..IDLE };
    let right = SlotState { x: 900, y: 750, ..IDLE };
    assert!(pad.confirm_idle(1, &[left, right], true));
    let first = report(&mut pad, &[TrackingId(0)]);
    assert_eq!((first.touches[0].x, first.touches[0].y), (1.0, 0.25));
    assert!(matches!(pad.push(Dropped), Update::Cancel));
    assert!(matches!(pad.push(END), Update::QueryState));
    assert!(pad.confirm_idle(1, &[right, left], true));
    let next = report(&mut pad, &[TrackingId(0)]);
    assert_eq!((next.touches[0].x, next.touches[0].y), (0.0, 0.75));
}

#[test]
fn an_invalid_queried_axis_cannot_reuse_the_position_from_before_loss() {
    let mut pad = pad();
    report(&mut pad, &[TrackingId(0), X(-40), Y(1250)]);
    assert!(matches!(pad.push(Dropped), Update::Cancel));
    assert!(matches!(pad.push(END), Update::QueryState));
    assert!(pad.confirm_idle(0, &[SlotState { x: -101, ..IDLE }, IDLE], true));
    let partial = report(&mut pad, &[TrackingId(4), Y(800)]);
    assert!(partial.blocked && partial.touches.is_empty());
    assert!(report(&mut pad, &[X(0)]).blocked);
    assert!(report(&mut pad, &[TrackingId(-1)]).is_lift());
    assert!(!report(&mut pad, &[TrackingId(5), Y(900)]).blocked);
}

#[test]
fn multiple_slots_keep_independent_positions_and_block_until_all_lift() {
    let mut pad = pad();
    report(&mut pad, &[TrackingId(0), X(-100), Y(1250)]);
    let two = report(&mut pad, &[Slot(1), TrackingId(1), X(900), Y(500)]);
    assert!(two.blocked);
    assert_eq!(two.touches.len(), 2);
    assert_eq!((two.touches[0].x, two.touches[1].x), (0.0, 1.0));
    let one = report(&mut pad, &[Slot(0), TrackingId(-1)]);
    assert!(one.blocked);
    assert_eq!(one.touches[0].id, 1);
    assert!(report(&mut pad, &[Slot(1), TrackingId(-1)]).is_lift());
}

#[test]
fn palm_bad_coordinates_or_extra_contact_cannot_turn_into_a_swipe() {
    for bad in [ToolType(2), X(-101), Y(1501)] {
        let mut pad = pad();
        let frame = report(&mut pad, &[TrackingId(0), X(0), Y(900), bad]);
        assert!(frame.blocked && frame.touches.is_empty());
        assert!(report(&mut pad, &[ToolType(0), X(0), Y(900)]).blocked);
        assert!(report(&mut pad, &[TrackingId(-1)]).is_lift());
    }
    let mut pad = pad();
    report(&mut pad, &[TrackingId(1), X(0), Y(900)]);
    assert!(matches!(pad.push(Report { blocked: true }), Update::Complete(frame) if frame.blocked));
    assert!(report(&mut pad, &[Y(600)]).blocked);
}

#[test]
fn idle_query_must_cover_every_slot_and_match_a_packet_boundary() {
    let mut pad = Decoder::new(2, (0, 1), (0, 1)).unwrap();
    assert!(!pad.confirm_idle(0, &[], true));
    assert!(!pad.confirm_idle(0, &[IDLE], true));
    assert!(!pad.confirm_idle(0, &[IDLE, DOWN], true));
    assert!(!pad.confirm_idle(0, &[IDLE; 2], false));
    assert!(matches!(pad.push(X(1)), Update::Pending));
    assert!(!pad.confirm_idle(0, &[IDLE; 2], true));
    assert!(matches!(pad.push(Report { blocked: false }), Update::QueryState));
    assert!(pad.confirm_idle(1, &[IDLE; 2], true));
    report(&mut pad, &[TrackingId(0), X(1), Y(0)]);
    assert!(report(&mut pad, &[Slot(1), TrackingId(-1)]).is_lift());
}

#[test]
fn lost_or_corrupt_events_require_a_report_boundary_and_a_verified_idle_device() {
    for loss in [Dropped, Slot(-1), Slot(2), TrackingId(-2)] {
        let mut pad = Decoder::new(2, (0, 1), (0, 1)).unwrap();
        assert!(matches!(pad.push(TrackingId(1)), Update::Pending));
        assert!(matches!(pad.push(Report { blocked: false }), Update::QueryState));
        assert!(!pad.confirm_idle(2, &[IDLE; 2], true));
        assert!(pad.confirm_idle(1, &[IDLE; 2], true));
        report(&mut pad, &[TrackingId(1), X(0), Y(1)]);
        assert!(matches!(pad.push(loss), Update::Cancel));
        assert!(!pad.confirm_idle(1, &[IDLE; 2], true));
        assert!(matches!(pad.push(TrackingId(-1)), Update::Pending));
        assert!(matches!(pad.push(Report { blocked: false }), Update::QueryState));
        assert!(matches!(pad.push(Y(0)), Update::Pending));
        assert!(matches!(pad.push(Report { blocked: false }), Update::QueryState));
        assert!(pad.confirm_idle(0, &[IDLE; 2], true));
        assert!(report(&mut pad, &[]).is_lift());
        assert!(!report(&mut pad, &[TrackingId(0), X(0), Y(1)]).blocked);
    }
}

#[test]
fn a_palm_remains_a_palm_across_recovery_and_slot_reuse() {
    let mut pad = pad();
    assert!(matches!(pad.push(Dropped), Update::Cancel));
    assert!(matches!(pad.push(END), Update::QueryState));
    let palm = SlotState { tool_type: 2, ..IDLE };
    assert!(pad.confirm_idle(1, &[IDLE, palm], true));
    for id in [0, 1] {
        let contact = report(&mut pad, &[TrackingId(id), X(-40), Y(1250)]);
        assert!(contact.blocked && contact.touches.is_empty());
        assert!(report(&mut pad, &[TrackingId(-1)]).is_lift());
    }
    assert!(!report(&mut pad, &[TrackingId(2), ToolType(0), X(-40), Y(1250)]).blocked);
}

fn preview() -> TouchpadPreview {
    let settings = Settings { remember_live: true, hold: true, startup: true, ..Settings::default() };
    TouchpadPreview::new(2, (0, 100), (0, 100), settings).unwrap()
}

fn start(view: &mut TouchpadPreview, now: u32) {
    for event in [TrackingId(0), X(6), Y(75)] {
        assert_eq!(view.push(event, now), Step::Pending);
        assert!(view.snapshot().touches.is_empty());
    }
    assert_eq!(view.push(END, now), Step::Refresh);
    assert_eq!(view.snapshot().touches.len(), 1);
    assert!(view.snapshot().edge.is_some());
}

#[test]
fn loss_clears_preview_immediately_and_only_a_fresh_gesture_changes_the_meter() {
    let mut view = preview();
    assert!(view.confirm_idle(0, &[IDLE; 2], true, 0));
    start(&mut view, 1);
    assert_eq!(view.push(Y(25), 2), Step::Pending);
    assert_eq!(view.push(Dropped, 2), Step::Refresh);
    assert!(view.snapshot().touches.is_empty());
    assert_eq!(view.snapshot().edge, None);
    assert_eq!(view.push(TrackingId(-1), 3), Step::Pending);
    assert_eq!(view.push(END, 3), Step::QueryState);
    assert!(!view.confirm_idle(0, &[DOWN, IDLE], true, 4));
    assert_eq!(view.push(Y(25), 5), Step::Pending);
    assert_eq!(view.push(END, 5), Step::QueryState);
    assert_eq!(view.snapshot().volume, Some(50));
    assert!(view.confirm_idle(0, &[IDLE; 2], true, 6));
    start(&mut view, 7);
    view.push(Y(25), 87);
    assert_eq!(view.push(END, 87), Step::Refresh);
    assert_eq!(view.snapshot().volume, Some(80));
}

#[test]
fn a_stale_reader_cannot_resume_after_disconnect_or_supply_a_lift_to_its_replacement() {
    let mut old = preview();
    assert!(old.confirm_idle(0, &[IDLE; 2], true, 0));
    start(&mut old, 1);
    old.disconnect();
    assert!(old.snapshot().touches.is_empty());
    assert_eq!(old.snapshot().edge, None);
    let mut new = preview();
    assert!(!new.confirm_idle(0, &[DOWN, IDLE], true, 2));
    for event in [Dropped, TrackingId(-1), END] {
        assert_eq!(old.push(event, 3), Step::Pending);
    }
    assert!(!old.confirm_idle(0, &[IDLE; 2], true, 4));
    for event in [TrackingId(0), X(6), Y(25)] {
        assert_eq!(new.push(event, 5), Step::Pending);
    }
    assert_eq!(new.push(END, 5), Step::QueryState);
    assert!(new.snapshot().touches.is_empty());
    assert!(new.confirm_idle(0, &[IDLE; 2], true, 6));
    start(&mut new, 7);
    let view = new.snapshot();
    assert!(!view.live && !view.settings.remember_live && !view.settings.hold && !view.settings.startup);
    assert_eq!(view.volume, Some(50));
}

#[test]
fn a_timeout_clears_the_dot_without_rearming_an_unlifted_contact() {
    let mut view = preview();
    assert!(view.confirm_idle(0, &[IDLE; 2], true, 0));
    start(&mut view, 1);
    view.tick(250);
    assert_eq!(view.snapshot().touches.len(), 1);
    view.tick(251);
    assert!(view.snapshot().touches.is_empty());
    view.push(Y(25), 252);
    view.push(END, 252);
    assert_eq!(view.snapshot().edge, None);
    assert_eq!(view.snapshot().volume, Some(50));
    view.push(TrackingId(-1), 253);
    view.push(END, 253);
    start(&mut view, 254);
}

#[test]
fn late_axes_cannot_leak_into_the_next_report_or_rearm_from_an_old_query() {
    let mut view = preview();
    assert!(view.confirm_idle(0, &[IDLE; 2], true, 0));
    start(&mut view, 1);
    view.tick(80);
    assert_eq!(view.push(Y(25), 79), Step::Refresh);
    assert_eq!(view.push(END, 81), Step::QueryState);
    assert_eq!(view.snapshot().volume, Some(50));
    assert!(view.snapshot().touches.is_empty());
    assert!(!view.confirm_idle(0, &[IDLE; 2], true, 80));
    assert!(view.confirm_idle(0, &[IDLE; 2], true, 82));
    start(&mut view, 83);
    assert!(!view.confirm_idle(0, &[IDLE; 2], true, 500));
    assert_eq!(view.snapshot().touches.len(), 1);
}
