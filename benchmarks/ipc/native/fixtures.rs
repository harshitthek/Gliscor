use crate::gesture::{
    zones::{Binding, Shortcut, Zones},
    Action, Edge, Frame, Settings, Touch,
};
use crate::runtime::{Runtime, Snapshot};
use std::time::{Duration, Instant};

// Use the application's own recognizer in Preview. No input listener, output
// worker, sign-in handler, settings file or single-instance plugin is started.
fn replay(mut state: Runtime, path: Vec<Vec<Touch>>) -> Vec<Snapshot> {
    let start = Instant::now();
    path.into_iter()
        .enumerate()
        .map(|(i, touches)| {
            let frame = Frame { touches, blocked: false };
            assert!(!state.receive(Ok(frame), start + Duration::from_millis(i as u64 * 40)));
            state.view.clone()
        })
        .collect()
}

fn one(x: f32, y: f32) -> Vec<Touch> {
    vec![Touch { id: 3, x, y }]
}

pub fn cases() -> Vec<(&'static str, Vec<Snapshot>)> {
    let idle = Snapshot { status: "Touchpad connected", ..Snapshot::default() };
    let mut swipe: Vec<_> = (0..15).map(|i| one(0.0625, (15 - i) as f32 / 16.0)).collect();
    swipe.push(vec![]);
    let multi = vec![
        one(0.0625, 0.75),
        one(0.0625, 0.625),
        (0..5).map(|id| Touch { id, x: id as f32 / 8.0, y: 0.5 }).collect(),
        one(0.0625, 0.25),
        vec![],
    ];
    let mut guide = Runtime::default();
    guide.request_calibration(Some(Edge::Left), 0, 1000, 1, true).unwrap();
    let mut strokes = Vec::new();
    for y in [0.875, 0.75, 0.625] {
        strokes.extend([one(0.0625, y), one(0.0625, 0.125), vec![]]);
    }
    let shortcut = Shortcut { ctrl: true, alt: false, shift: true, key: b'K' };
    let zones = Zones {
        top: Binding::Shortcut { shortcut },
        lower_right: Action::Volume,
        corners: true,
        ..Zones::default()
    };
    let mut layout = Runtime::default();
    layout.configure(Settings { zones, ..Settings::default() }, false);
    let across = vec![one(0.25, 0.0625), one(0.5, 0.0625), one(0.75, 0.0625), vec![]];
    let missing = Snapshot { live: true, volume: None, brightness: None, reading: true, ..idle.clone() };
    let zero = Snapshot {
        brightness: Some(0),
        volume: Some(0),
        reading: false,
        muted: true,
        preview_epoch: 1,
        ..missing.clone()
    };
    // Fail before measuring if a recognizer change turns a case into idle frames.
    let swipe = replay(Runtime::default(), swipe);
    let cancel = replay(Runtime::default(), multi);
    let calibration = replay(guide, strokes);
    let shortcut = replay(layout, across);
    assert!(swipe.iter().any(|s| s.edge == Some(Edge::Left) && s.volume != idle.volume));
    assert!(cancel[2].touches.len() == 5 && cancel[2].edge.is_none() && cancel[2].feedback.is_some());
    assert_eq!(calibration[8].calibration.as_ref().unwrap().samples.len(), 3);
    assert!(shortcut.iter().any(|s| s.layout.as_ref().is_some_and(|z| z.media.is_some())));
    vec![
        ("idle", vec![idle]),
        ("swipe", swipe),
        ("cancel", cancel),
        ("calibration", calibration),
        ("shortcut", shortcut),
        ("levels", vec![missing, zero.clone(), zero]),
    ]
}
