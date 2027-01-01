use crate::editor::{calibration_width, index, keys, propose, Editing};
use crate::gesture::zones::{
    Axis, Binding, Command, CornerKind, Media, Segment, Shortcut, Strip, ZonePreview,
};
use crate::gesture::{Action, Edge};
use crate::runtime::Snapshot;
use crate::{AppWindow, Desk, Dot, EdgeView, Editor, StripView};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

fn action_name(a: Action) -> SharedString {
    match a {
        Action::Volume => "Volume",
        Action::Brightness => "Brightness",
        Action::Off => "Disabled",
    }
    .into()
}

fn key_name(key: u8) -> String {
    match key {
        0 => "Choose a key".into(),
        0x25..=0x28 => ["Left", "Up", "Right", "Down"][usize::from(key - 0x25)].to_string(),
        0x70..=0x7b => format!("F{}", key - 0x6f),
        k => char::from(k).to_string(),
    }
}

pub fn key_names() -> ModelRc<SharedString> {
    labels_for(keys())
}

pub fn global_key_names() -> ModelRc<SharedString> {
    // Windows reserves F12 globally. Zone actions can still send it to an app.
    labels_for(keys().filter(|key| *key != 0x7b))
}

fn labels_for(options: impl Iterator<Item = u8>) -> ModelRc<SharedString> {
    let labels: Vec<_> = options.map(|k| SharedString::from(key_name(k))).collect();
    ModelRc::new(VecModel::from(labels))
}

pub fn find_choice(choices: ModelRc<SharedString>, current: i32, text: SharedString) -> i32 {
    let [key] = text.as_str().as_bytes() else { return -1 };
    if !key.is_ascii_alphanumeric() {
        return -1;
    }
    let count = choices.row_count();
    let start = usize::try_from(current.saturating_add(1)).unwrap_or(0);
    (0..count)
        .map(|offset| (start + offset) % count)
        .find(|&i| {
            choices.row_data(i).is_some_and(|word| {
                word.as_str().as_bytes().first().is_some_and(|b| b.eq_ignore_ascii_case(key))
            })
        })
        .map_or(-1, |i| i as i32)
}

pub fn chord(key: Shortcut) -> String {
    let modifier = if key.ctrl { "Ctrl" } else { "Alt" };
    let shift = if key.shift { " + Shift" } else { "" };
    let name = if key.key == 0 { "…".into() } else { key_name(key.key) };
    format!("{modifier}{shift} + {name}")
}

const SPEEDS: [&str; 5] = ["Slowest", "Slow", "Normal", "Fast", "Fastest"];

fn shortcut(b: Binding) -> SharedString {
    if let Binding::Shortcut { shortcut } = b {
        chord(shortcut).into()
    } else {
        SharedString::default()
    }
}

fn zone_readout(map: &ZonePreview, data: &mut Editor) -> SharedString {
    let active = map.active.and_then(|i| map.regions.get(i));
    data.zone_active = active.is_some();
    if let Some(Binding::Level(level)) = active.map(|r| r.tuning.action) {
        data.zone_meter = action_name(level);
    }
    if let Some(m) = map.media {
        data.zone_detail = if let Some(corner) = map.corner {
            let side = if corner.side == Strip::Left { "left" } else { "right" };
            let kind = if corner.kind == CornerKind::Tap { "Tap" } else { "Hold" };
            data.corner_hit = match (corner.end, corner.side) {
                (Strip::Top, Strip::Left) => 1,
                (Strip::Top, Strip::Right) => 2,
                (Strip::Bottom, Strip::Left) => 3,
                (Strip::Bottom, Strip::Right) => 4,
                _ => 0,
            };
            format!("{:?} {side} · {kind}", corner.end).into()
        } else if m.count == 1 {
            "1 step".into()
        } else {
            format!("{} steps", m.count).into()
        };
        return match m.command {
            Command::Previous => "Previous track",
            Command::Next => "Next track",
            Command::PlayPause => "Play / pause",
            Command::Mute => "Toggle mute",
            Command::SeekBack => "Back 10s",
            Command::SeekForward => "Forward 10s",
            Command::Shortcut(key) => return chord(key).into(),
        }
        .into();
    }
    let Some(region) = active else { return SharedString::default() };
    let action = region.tuning.action;
    data.zone_detail = match action {
        Binding::Level(Action::Off) => "Off",
        Binding::Level(Action::Volume) => "Volume",
        Binding::Level(Action::Brightness) => "Brightness",
        Binding::Media(Media::Seek) => "Swipe 16% to seek 10 seconds",
        Binding::Media(Media::Tracks) => "Swipe 16% per track",
        Binding::Media(Media::PlayPause | Media::Mute) => "Swipe 16% to toggle once",
        Binding::Shortcut { .. } => "Swipe 16% to trigger once",
    }
    .into();
    match action {
        Binding::Media(Media::PlayPause) => "Play / pause".into(),
        Binding::Media(Media::Mute) => "Toggle mute".into(),
        Binding::Shortcut { shortcut } => chord(shortcut).into(),
        _ => region_name(region.strip, region.segment),
    }
}

fn region_name(strip: Strip, segment: Segment) -> SharedString {
    match (strip, segment) {
        (Strip::Left, Segment::Upper) => "Upper left",
        (Strip::Left, Segment::Lower) => "Lower left",
        (Strip::Right, Segment::Upper) => "Upper right",
        (Strip::Right, Segment::Lower) => "Lower right",
        (Strip::Left, _) => "Left",
        (Strip::Right, _) => "Right",
        (Strip::Top, _) => "Top",
        (Strip::Bottom, _) => "Bottom",
    }
    .into()
}

fn strip_views(map: &ZonePreview, data: &mut Editor) -> Vec<StripView> {
    let mut strips = Vec::with_capacity(map.regions.len());
    let mut horizontal = false;
    data.overlaps = map.has_overlap();
    for (i, r) in map.regions.iter().enumerate() {
        let across = r.axis == Axis::Horizontal;
        let action = r.tuning.action;
        let off = action == Binding::Level(Action::Off);
        horizontal |= across && !off;
        let caption = match action {
            Binding::Level(Action::Off) => if across { "Off" } else { "–" }.into(),
            Binding::Level(level) if across => format!("{} →", action_name(level)),
            Binding::Level(_) => if r.tuning.reverse { "↓" } else { "↑" }.into(),
            Binding::Media(Media::Tracks) => "← Previous · Next →".into(),
            Binding::Media(Media::Seek) => "← 10s · 10s →".into(),
            Binding::Media(Media::PlayPause) => "← Play / pause →".into(),
            Binding::Media(Media::Mute) => "← Toggle mute →".into(),
            Binding::Shortcut { shortcut } => chord(shortcut),
        };
        let slot = match r.strip {
            _ if r.segment == Segment::Upper => -1,
            Strip::Top => 0,
            Strip::Bottom => 1,
            Strip::Left => 2,
            Strip::Right => 3,
        };
        strips.push(StripView {
            x: r.x.into(),
            y: r.y.into(),
            w: r.width.into(),
            h: r.height.into(),
            horizontal: across,
            off,
            active: map.active == Some(i),
            caption: caption.into(),
            slot,
            audio: action == Binding::Level(Action::Volume),
        });
    }
    data.zone_detail = if !horizontal {
        "Choose a top or bottom action to try a horizontal swipe."
    } else if data.overlaps && map.options.corners {
        "Tap a striped corner to play or pause. Hold ½ second and lift to toggle mute."
    } else if [map.options.top, map.options.bottom].contains(&Binding::Media(Media::PlayPause)) {
        "Swipe 16% across the strip, then lift. A click cancels the swipe."
    } else if [map.options.top, map.options.bottom].contains(&Binding::Media(Media::Tracks)) {
        "Swipe 16% of the pad width per track."
    } else if data.overlaps {
        "In a striped corner, swipe straight along either edge."
    } else {
        "Swipe along a strip."
    }
    .into();
    strips
}

fn dots(values: Vec<Dot>) -> ModelRc<Dot> {
    if values.is_empty() {
        ModelRc::default()
    } else {
        ModelRc::new(VecModel::from(values))
    }
}

pub fn present(ui: &AppWindow, editing: &Editing, v: &Snapshot) {
    crate::paint::backdrop(ui, editing.modal);
    let desk = ui.global::<Desk>();
    let s = editing.pending.unwrap_or(v.settings);
    let applied = if v.live { v.settings } else { s };
    let side = |right| {
        let tuning = if right { s.right } else { s.left };
        let mut active = if right { applied.right } else { applied.left };
        if v.zones.is_some() {
            active.action = if right { Action::Brightness } else { Action::Volume };
        }
        let cursor = if right { s.cursor.right } else { s.cursor.left };
        let level = match active.action {
            Action::Volume => v.volume,
            Action::Brightness => v.brightness,
            Action::Off => None,
        };
        let level = level.unwrap_or(if v.reading && active.action != Action::Off { -2 } else { -1 });
        if right {
            desk.set_right_level(level);
        } else {
            desk.set_left_level(level);
        }
        EdgeView {
            width_pct: tuning.width.into(),
            applied_width: active.width.into(),
            action: action_name(tuning.action),
            applied: action_name(active.action),
            reversed: active.reverse,
            muted: active.action == Action::Volume && v.muted,
            engaged: v.edge == Some(if right { Edge::Right } else { Edge::Left }),
            hold: cursor.enabled,
            delay: cursor.delay_ms.into(),
            distance: cursor.travel.into(),
        }
    };
    let current = if editing.right { s.right } else { s.left };
    let zones = v.zones.as_ref().map(|z| z.options).unwrap_or(applied.zones);
    let guide = if v.zones.is_some() {
        "zones"
    } else if v.calibration.is_some() {
        "calibrate"
    } else {
        ""
    };
    let mut data = Editor {
        left: side(false),
        right: side(true),
        right_active: editing.right,
        linked: s.linked,
        speed: current.sensitivity.into(),
        reverse: current.reverse,
        hold: s.hold,
        hold_available: v.hold_available,
        hold_changed: !s.cursor.is_default(),
        hold_draft: !v.settings.hold || v.settings.cursor != s.cursor,
        horizontal: s.cursor.horizontal,
        indicator: s.indicator,
        typing: s.typing_ms.into(),
        startup: s.startup,
        remember: s.remember_live,
        recovery: v.recovery,
        changed: editing.pending.is_some(),
        live: v.live,
        guide: guide.into(),
        modal: editing.modal.into(),
        points: editing.points,
        top: index(zones.top),
        bottom: index(zones.bottom),
        lower_left: index(Binding::Level(zones.lower_left)),
        lower_right: index(Binding::Level(zones.lower_right)),
        top_key: shortcut(zones.top),
        bottom_key: shortcut(zones.bottom),
        corners: zones.corners,
        proposed_width: 22,
        ..Default::default()
    };
    data.zone_change = zones != s.zones;
    if let Some(map) = &v.zones {
        // Preserve keyboard focus on the map during touch reports.
        let strips = strip_views(map, &mut data);
        let current = desk.get_strips();
        if current.row_count() == strips.len() {
            for (index, strip) in strips.into_iter().enumerate() {
                if current.row_data(index).as_ref() != Some(&strip) {
                    current.set_row_data(index, strip);
                }
            }
        } else {
            desk.set_strips(ModelRc::new(VecModel::from(strips)));
        }
    } else if desk.get_strips().row_count() != 0 {
        desk.set_strips(ModelRc::default());
    }
    if let Some(key) = editing.chord {
        data.key_index = keys().position(|k| k == key.key).unwrap_or(0) as i32;
        data.key_alt = key.alt;
        data.key_shift = key.shift;
        data.key_chord = chord(key).into();
        data.key_valid = key.valid();
    }
    if let Some(side) = editing.trial {
        let right = side == Edge::Right;
        data.trial = if right { "right" } else { "left" }.into();
        data.other = !editing.both && (if right { s.left } else { s.right }).action != Action::Off;
        let mut labels = Vec::new();
        for (name, before, after, selected) in
            [("Left", v.settings.left, s.left, !right), ("Right", v.settings.right, s.right, right)]
        {
            if editing.both || selected {
                labels.push(format!(
                    "{} {}% {} → {}% {}",
                    name,
                    before.width,
                    SPEEDS[before.sensitivity as usize - 1],
                    after.width,
                    SPEEDS[after.sensitivity as usize - 1]
                ));
            }
        }
        data.summary = labels.join("      ").into();
    }
    let mut starts = Vec::new();
    let mut note = if v.recovery {
        "Settings could not be loaded. Review them before using Live."
    } else if v.live && editing.pending.is_some() {
        "Unsaved changes. Live uses saved settings."
    } else if v.live && v.layout.as_ref().is_some_and(ZonePreview::active_corners) {
        "Tap an assigned corner lightly to play or pause. A click cancels the gesture."
    } else if v.live && [zones.top, zones.bottom].contains(&Binding::Media(Media::PlayPause)) {
        "Swipe 16% across the assigned strip, then lift to repeat. A click cancels the gesture."
    } else if v.live {
        "Swipes adjust Windows, even when minimized."
    } else if v.zones.is_some() {
        "Preview only. Choose Keep zones, then Apply changes. Done or Esc discards zone edits."
    } else if editing.pending.is_some() && zones != v.settings.zones {
        "Apply changes, then choose Live to use these zones."
    } else if editing.pending.is_some() {
        "Previewing unsaved changes."
    } else {
        "Slide a finger along either edge to try it."
    };
    if let Some(c) = &v.calibration {
        data.proposed_width = calibration_width(c).unwrap_or(22).into();
        data.count = c.samples.len() as i32;
        for (i, sample) in c.samples.iter().enumerate() {
            let (x, y) = sample.start();
            starts.push(Dot { x, y, number: (i + 1).to_string().into() });
        }
        note = c.message.unwrap_or(if s.linked {
            "Changing this edge will unlink it. The other edge keeps its tuning."
        } else {
            "Calibration stays in Preview. Apply changes to save."
        });
        data.proposed = match propose(c, s, editing.points) {
            Some((new, actual)) => {
                let edge = if editing.right { new.right } else { new.left };
                let mut distances = c.samples.iter().map(|sample| sample.travel()).collect::<Vec<_>>();
                distances.sort_unstable_by(f32::total_cmp);
                let suffix = if actual == editing.points { "" } else { " (closest speed)" };
                data.detail = format!(
                    "{}% median travel · {actual} points per swipe{suffix}",
                    (distances[1] * 100.0).round()
                )
                .into();
                format!(
                    "{}% → {}% wide · {} → {}",
                    current.width,
                    edge.width,
                    SPEEDS[current.sensitivity as usize - 1],
                    SPEEDS[edge.sensitivity as usize - 1]
                )
            }
            None if data.count == 3 && (1..=50).contains(&editing.points) => {
                "Start over closer to the edge or cancel to tune manually.".into()
            }
            None if data.count == 3 => "Enter a whole number from 1 to 50.".into(),
            None => c
                .message
                .unwrap_or("Start in the orange strip. Swipe up or down with one finger, then lift.")
                .to_owned(),
        }
        .into();
    }
    let hold = if !applied.hold {
        ""
    } else if v.live && !v.hold_available {
        "Pointer hold unavailable"
    } else if v.hold_ready {
        if v.live {
            "Pointer held"
        } else {
            "Would hold pointer"
        }
    } else {
        ""
    };
    desk.set_hold_note(hold.into());
    desk.set_coordinates(match v.touches.as_slice() {
        [] => SharedString::default(),
        [_] if v.hold_ready => hold.into(),
        [point] => format!("X {:.1}%    Y {:.1}%", point.x * 100.0, point.y * 100.0).into(),
        _ => "Lift all fingers".into(),
    });
    let zone = v.zones.as_ref().or(v.layout.as_ref());
    // A step counts a recognized gesture. Do not leave it looking like
    // confirmation of playback when Windows has refused the command.
    let readout = zone
        .filter(|map| !v.live || v.command_error.is_none() || map.media.is_none())
        .map(|map| zone_readout(map, &mut data))
        .unwrap_or_default();
    desk.set_zone_note(readout);
    if let (Some(_), Some(message)) = (&v.zones, v.feedback) {
        data.zone_detail = message.into();
    }
    if !starts.is_empty() || desk.get_starts().row_count() != 0 {
        desk.set_starts(dots(starts));
    }
    // Reuse the contact repeater across motion reports from the same swipe.
    let contacts = desk.get_contacts();
    let points = v.touches.iter().map(|p| Dot { x: p.x, y: p.y, number: SharedString::default() });
    if contacts.row_count() == v.touches.len() {
        for (row, point) in points.enumerate() {
            contacts.set_row_data(row, point);
        }
    } else {
        desk.set_contacts(dots(points.collect()));
    }
    desk.set_data(data);
    desk.set_status(v.status.into());
    desk.set_error(if editing.error.is_empty() {
        v.command_error.or(v.error).unwrap_or("").into()
    } else {
        editing.error.as_str().into()
    });
    desk.set_note(v.feedback.unwrap_or(note).into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture::zones::{Corner, MediaPreview, Zones};
    use crate::gesture::Settings;

    #[test]
    fn corners_require_a_real_intersection_with_an_enabled_side() {
        let mut settings = Settings::default();
        settings.left.action = Action::Off;
        settings.right.action = Action::Off;
        let play = Binding::Media(Media::PlayPause);
        for (top, bottom, overlaps) in [(play, Binding::default(), false), (Binding::default(), play, true)] {
            let options = Zones { top, bottom, lower_left: Action::Volume, ..Zones::default() };
            let mut data = Editor::default();
            let strips = strip_views(&ZonePreview::new(settings, options), &mut data);
            assert_eq!(data.overlaps, overlaps);
            assert_eq!(strips.len(), 5);
            assert!(data.zone_detail.as_str().contains("16%"));
        }
    }

    #[test]
    fn picker_letters_cycle_and_ignore_non_text_keys() {
        assert_eq!(find_choice(key_names(), 0, "z".into()), 26);
        assert_eq!(find_choice(key_names(), 26, "0".into()), 27);
        assert_eq!(find_choice(key_names(), 6, "F".into()), 41);
        assert_eq!(find_choice(key_names(), 52, "f".into()), 6);
        assert_eq!(find_choice(ModelRc::default(), -1, "a".into()), -1);
        for key in ["", "zz", "!", "←"] {
            assert_eq!(find_choice(key_names(), 0, key.into()), -1);
        }
    }

    #[test]
    fn zone_readout_names_the_split_and_its_assigned_meter() {
        let options = Zones { lower_left: Action::Brightness, ..Zones::default() };
        let mut map = ZonePreview::new(Settings::default(), options);
        let mut data = Editor::default();
        assert!(zone_readout(&map, &mut data).is_empty());
        assert!(!data.zone_active);
        map.active = map.regions.iter().position(|r| r.strip == Strip::Left && r.segment == Segment::Lower);
        assert_eq!(zone_readout(&map, &mut data).as_str(), "Lower left");
        assert_eq!(data.zone_detail.as_str(), "Brightness");
        assert_eq!(data.zone_meter.as_str(), "Brightness");
        assert!(data.zone_active);
    }

    #[test]
    fn zone_readout_distinguishes_media_steps_and_corner_gestures() {
        let options = Zones { top: Binding::Media(Media::Tracks), corners: true, ..Zones::default() };
        let mut map = ZonePreview::new(Settings::default(), options);
        map.active = map.regions.iter().position(|r| r.strip == Strip::Top);
        let mut data = Editor::default();
        assert_eq!(zone_readout(&map, &mut data).as_str(), "Top");
        assert_eq!(data.zone_detail.as_str(), "Swipe 16% per track");
        for (count, label) in [(1, "1 step"), (2, "2 steps")] {
            map.media = Some(MediaPreview { command: Command::Next, count });
            assert_eq!(zone_readout(&map, &mut data).as_str(), "Next track");
            assert_eq!(data.zone_detail.as_str(), label);
            assert_eq!(data.corner_hit, 0);
        }
        map.active = None;
        map.media = Some(MediaPreview { command: Command::PlayPause, count: 1 });
        map.corner = Some(Corner { side: Strip::Right, end: Strip::Top, kind: CornerKind::Tap });
        assert_eq!(zone_readout(&map, &mut data).as_str(), "Play / pause");
        assert_eq!(data.zone_detail.as_str(), "Top right · Tap");
        assert_eq!(data.corner_hit, 2);
    }
}
