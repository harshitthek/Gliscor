use super::*;
use objc2_foundation::NSObject;

fn stroke(x: f64) -> (Trial, Retained<NSObject>) {
    let finger = NSObject::new();
    let mut trial = Trial::new();
    trial.touch(0.0, finger.clone(), NSTouchPhase::Began, x, 0.25);
    (trial, finger)
}

#[test]
fn physical_up_increases_the_selected_meter_and_lift_clears_contact() {
    for (x, edge, levels) in
        [(0.05, Edge::Left, (Some(80), Some(50))), (0.95, Edge::Right, (Some(50), Some(80)))]
    {
        let (mut trial, finger) = stroke(x);
        assert_eq!(trial.edge, Some(edge));
        trial.touch(0.08, finger.clone(), NSTouchPhase::Moved, x, 0.75);
        assert_eq!(trial.levels(), levels);
        trial.touch(0.09, finger, NSTouchPhase::Ended, x, 0.75);
        assert!(trial.lifted);
        assert!(trial.replay.snapshot().touches.is_empty());
        assert_eq!(trial.replay.snapshot().edge, None);
    }
}

#[test]
fn motion_cannot_replace_a_missing_or_center_start() {
    for x in [None, Some(0.5), Some(f64::NAN), Some(1.1)] {
        let mut trial = Trial::new();
        let finger = NSObject::new();
        if let Some(x) = x {
            trial.touch(0.0, finger.clone(), NSTouchPhase::Began, x, 0.25);
        }
        trial.touch(0.01, finger.clone(), NSTouchPhase::Moved, 0.05, 0.25);
        trial.touch(0.08, finger, NSTouchPhase::Moved, 0.05, 0.75);
        assert_eq!(trial.edge, None);
        assert_eq!(trial.levels(), (Some(50), Some(50)));
    }
}

#[test]
fn interruptions_clear_preview_and_cannot_restart_in_the_same_trial() {
    for reason in 0..4 {
        let (mut trial, finger) = stroke(0.05);
        match reason {
            0 => trial.cancel(),
            1 => trial.touch(0.02, NSObject::new(), NSTouchPhase::Moved, 0.05, 0.75),
            2 => trial.touch(0.02, finger.clone(), NSTouchPhase::Cancelled, 0.05, 0.75),
            _ => trial.touch(0.02, NSObject::new(), NSTouchPhase::Began, 0.95, 0.25),
        }
        assert!(trial.replay.snapshot().touches.is_empty());
        trial.touch(0.04, finger.clone(), NSTouchPhase::Began, 0.05, 0.25);
        trial.touch(0.09, finger, NSTouchPhase::Moved, 0.05, 0.75);
        assert_eq!(trial.levels(), (Some(50), Some(50)));
        assert!(!trial.lifted);
    }
}

#[test]
fn empty_trials_wrong_edges_and_center_starts_have_distinct_counts() {
    let mut totals = Totals::default();
    let left = Target::parse("left-up").unwrap();
    for trial in [Trial::new(), stroke(0.5).0, stroke(0.95).0, stroke(0.05).0] {
        totals.record(left, &trial);
    }
    assert_eq!((totals.trials, totals.correct, totals.missed, totals.wrong), (4, 1, 2, 1));
    assert_eq!(totals.complete, 0);
    let mut controls = Totals::default();
    let center = Target::parse("crossing").unwrap();
    controls.record(center, &Trial::new());
    controls.record(center, &stroke(0.05).0);
    assert_eq!((controls.missed, controls.false_starts, controls.correct), (1, 1, 0));
}

#[test]
fn a_quiet_contact_survives_the_report_timeout_until_lift() {
    for pause in [0.249, 0.250, 0.251, 1.0, 60.0] {
        let (mut trial, finger) = stroke(0.05);
        trial.touch(pause, finger.clone(), NSTouchPhase::Moved, 0.05, 0.75);
        assert_eq!(trial.levels(), (Some(80), Some(50)), "pause {pause}");
        trial.touch(pause + 1.0, finger, NSTouchPhase::Ended, 0.05, 0.75);
        assert!(trial.replay.snapshot().touches.is_empty());
        let mut totals = Totals::default();
        totals.record(Target::Edge(Edge::Left, true), &trial);
        assert_eq!((totals.correct, totals.complete), (1, 1));
    }
}

#[test]
fn a_pause_cannot_override_cancellation_or_a_change_of_contact() {
    for changed in [false, true] {
        let (mut trial, finger) = stroke(0.05);
        trial.touch(1.0, finger.clone(), NSTouchPhase::Stationary, 0.05, 0.25);
        if changed {
            trial.touch(2.0, NSObject::new(), NSTouchPhase::Moved, 0.05, 0.75);
        } else {
            trial.cancel();
        }
        trial.touch(3.0, finger, NSTouchPhase::Moved, 0.05, 0.75);
        assert!(trial.cancelled);
        assert!(trial.replay.snapshot().touches.is_empty());
        assert_eq!(trial.levels(), (Some(50), Some(50)));
    }
}

#[test]
fn invalid_updates_after_a_pause_cannot_move_the_meter() {
    for (time, phase) in [(0.9, NSTouchPhase::Moved), (1.1, NSTouchPhase::Touching)] {
        let (mut trial, finger) = stroke(0.05);
        trial.touch(1.0, finger.clone(), NSTouchPhase::Stationary, 0.05, 0.25);
        trial.touch(time, finger, phase, 0.05, 0.75);
        assert!(trial.cancelled);
        assert!(trial.replay.snapshot().touches.is_empty());
        assert_eq!(trial.levels(), (Some(50), Some(50)));
    }
}

#[test]
fn a_crossing_can_first_reach_the_strip_at_lift() {
    for x in [0.12, 0.88] {
        let (mut trial, finger) = stroke(0.5);
        trial.touch(0.08, finger, NSTouchPhase::Ended, x, 0.25);
        let mut center = Totals::default();
        let mut crossing = Totals::default();
        center.record(Target::Center, &trial);
        crossing.record(Target::Crossing, &trial);
        assert_eq!((center.complete, crossing.complete), (0, 1));
        assert_eq!(trial.levels(), (Some(50), Some(50)));
        assert!(trial.replay.snapshot().touches.is_empty());
    }
}

#[test]
fn center_controls_distinguish_staying_in_the_middle_from_entering_either_strip() {
    for x in [0.5, 0.12, 0.88] {
        let (mut trial, finger) = stroke(0.5);
        if x != 0.5 {
            trial.touch(0.05, finger.clone(), NSTouchPhase::Moved, x, 0.25);
        }
        trial.touch(0.07, finger, NSTouchPhase::Ended, x, 0.25);
        for (name, expected) in [("center", x == 0.5), ("crossing", x != 0.5)] {
            let mut totals = Totals::default();
            totals.record(Target::parse(name).unwrap(), &trial);
            assert_eq!(totals.correct, 1);
            assert_eq!(totals.complete, u32::from(expected), "{name} at {x}");
        }
    }
}

#[test]
fn a_correct_start_still_needs_motion_in_the_requested_direction_and_lift() {
    let mut totals = Totals::default();
    let down = Target::parse("right-down").unwrap();
    for i in 0..20 {
        let (mut trial, finger) = stroke(0.95);
        let end = if i == 0 { 0.75 } else { 0.05 };
        trial.touch(0.05, finger.clone(), NSTouchPhase::Moved, 0.95, end);
        if i != 1 {
            trial.touch(0.07, finger, NSTouchPhase::Ended, 0.95, end);
        }
        totals.record(down, &trial);
    }
    assert_eq!((totals.trials, totals.correct, totals.complete), (20, 20, 18));
    assert!(Target::parse("unknown").is_none());
}

#[test]
fn duplicate_updates_are_counted_once_and_latency_excludes_misses() {
    let mut totals = Totals::default();
    let target = Target::parse("left-up").unwrap();
    totals.record(target, &Trial::new());
    for delay in [0.04, 0.08] {
        let (mut trial, finger) = stroke(0.05);
        trial.touch(0.0, finger.clone(), NSTouchPhase::Began, 0.05, 0.25);
        trial.touch(0.01, finger.clone(), NSTouchPhase::Stationary, 0.05, 0.25);
        trial.touch(delay, finger.clone(), NSTouchPhase::Moved, 0.05, 0.75);
        trial.touch(delay, finger.clone(), NSTouchPhase::Moved, 0.05, 0.75);
        trial.touch(0.09, finger.clone(), NSTouchPhase::Moved, 0.05, 0.80);
        trial.touch(0.10, finger, NSTouchPhase::Ended, 0.05, 0.80);
        totals.record(target, &trial);
    }
    assert_eq!((totals.trials, totals.missed, totals.complete), (3, 1, 2));
    assert_eq!(totals.duplicates, 4);
    assert_eq!((totals.changes, totals.total_ms), (2, 120));
}

#[test]
fn paused_motion_uses_real_elapsed_time_for_the_first_change() {
    let (mut trial, finger) = stroke(0.05);
    trial.touch(1.5, finger.clone(), NSTouchPhase::Moved, 0.05, 0.75);
    trial.touch(1.5, finger.clone(), NSTouchPhase::Moved, 0.05, 0.75);
    trial.touch(1.6, finger, NSTouchPhase::Ended, 0.05, 0.75);
    let mut totals = Totals::default();
    totals.record(Target::Edge(Edge::Left, true), &trial);
    assert_eq!((totals.changes, totals.total_ms), (1, 1500));
    assert_eq!((totals.complete, totals.duplicates), (1, 1));
}

#[test]
fn a_touch_query_mask_cannot_substitute_for_first_contact() {
    let mut trial = Trial::new();
    trial.touch(0.0, NSObject::new(), NSTouchPhase::Touching, 0.05, 0.25);
    assert!(trial.cancelled);
    assert!(trial.began.is_none());
}

#[test]
fn simultaneous_or_resting_contacts_cannot_trigger_a_change() {
    for (count, resting) in [(2, false), (1, true), (0, false)] {
        let (mut trial, finger) = stroke(0.05);
        assert!(!trial.accepts(count, resting));
        trial.touch(0.02, finger, NSTouchPhase::Moved, 0.05, 0.75);
        assert!(trial.cancelled);
        assert!(trial.first_change.is_none());
    }
}

#[test]
fn stale_motion_cannot_change_the_meter_or_resurrect_a_finished_trial() {
    let (mut trial, finger) = stroke(0.05);
    trial.touch(0.04, finger.clone(), NSTouchPhase::Moved, 0.05, 0.26);
    trial.touch(0.03, finger.clone(), NSTouchPhase::Moved, 0.05, 0.75);
    assert!(trial.cancelled);
    trial.touch(0.06, finger, NSTouchPhase::Moved, 0.05, 0.75);
    assert!(trial.first_change.is_none());
    assert_eq!(trial.levels(), (Some(50), Some(50)));
}

#[test]
fn center_crossings_stay_neutral_through_lift_in_both_directions() {
    let mut totals = Totals::default();
    for edge in [0.05, 0.95] {
        let (mut trial, finger) = stroke(0.5);
        trial.touch(0.05, finger.clone(), NSTouchPhase::Moved, edge, 0.25);
        trial.touch(0.08, finger.clone(), NSTouchPhase::Moved, edge, 0.75);
        trial.touch(0.09, finger, NSTouchPhase::Ended, edge, 0.75);
        totals.record(Target::Crossing, &trial);
    }
    assert_eq!((totals.complete, totals.false_starts, totals.changes), (2, 0, 0));
}
