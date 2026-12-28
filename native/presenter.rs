use crate::editor::{index, propose, Editing};
use crate::gesture::zones::{Binding, Command, Shortcut, ZonePreview};
use crate::gesture::{Action, Edge};
use crate::runtime::Snapshot;
use crate::{AppWindow, Desk, Dot, EdgeView, Editor};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

fn action_name(a: Action) -> SharedString {
    match a {
        Action::Volume => "Volume",
        Action::Brightness => "Brightness",
        Action::Off => "Disabled",
    }.into()
}

fn chord(key: Shortcut) -> String {
    let modifier = if key.ctrl { "Ctrl" } else { "Alt" };
    let shift = if key.shift { "+Shift" } else { "" };
    let key = match key.key {
        0x25..=0x28 => ["Left","Up","Right","Down"][usize::from(key.key - 0x25)].to_string(),
        0x70..=0x7b => format!("F{}", key.key - 0x6f),
        k => char::from(k).to_string(),
    };
    format!("{modifier}{shift}+{key}")
}

fn shortcut(b: Binding) -> SharedString {
    if let Binding::Shortcut { shortcut } = b { chord(shortcut).into() } else { SharedString::default() }
}

fn zone_message(map: &ZonePreview) -> String {
    if let Some(m) = map.media {
        let name = match m.command {
            Command::Previous => "Previous track",
            Command::Next => "Next track",
            Command::PlayPause => "Play / pause",
            Command::Mute => "Toggle mute",
            Command::SeekBack => "Back 10s",
            Command::SeekForward => "Forward 10s",
            Command::Shortcut(key) => return chord(key),
        };
        return if m.count > 1 { format!("{name} × {}", m.count) } else { name.into() };
    }
    map.active.and_then(|i| map.regions.get(i))
        .map(|region| format!("{:?} edge", region.strip)).unwrap_or_default()
}

fn dots(values: Vec<Dot>) -> ModelRc<Dot> {
    if values.is_empty() { ModelRc::default() } else { ModelRc::new(VecModel::from(values)) }
}

pub fn present(ui: &AppWindow, editing: &Editing, v: &Snapshot) {
    let desk = ui.global::<Desk>();
    let s = editing.pending.unwrap_or(v.settings);
    let applied = if v.live { v.settings } else { s };
    let side = |right| {
        let tuning = if right { s.right } else { s.left };
        let active = if right { applied.right } else { applied.left };
        let cursor = if right { s.cursor.right } else { s.cursor.left };
        let level = match active.action {
            Action::Volume => v.volume,
            Action::Brightness => v.brightness,
            Action::Off => None,
        };
        EdgeView {
            width_pct: tuning.width.into(),
            action: action_name(tuning.action),
            applied: action_name(active.action),
            level: level.unwrap_or(if v.reading && active.action != Action::Off { -2 } else { -1 }),
            reversed: tuning.reverse,
            muted: active.action == Action::Volume && v.muted,
            engaged: v.edge == Some(if right { Edge::Right } else { Edge::Left }),
            hold: cursor.enabled,
            delay: cursor.delay_ms.into(),
            distance: cursor.travel.into(),
        }
    };
    let current = if editing.right { s.right } else { s.left };
    let zones = v.zones.as_ref().map(|z| z.options).unwrap_or(applied.zones);
    let guide = if v.zones.is_some() { "zones" } else if v.calibration.is_some() { "calibrate" } else { "" };
    let mut data = Editor {
        left: side(false),
        right: side(true),
        right_active: editing.right,
        linked: s.linked,
        speed: current.sensitivity.into(),
        reverse: current.reverse,
        hold: s.hold,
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
    let mut starts = Vec::new();
    let mut note = if v.live {
        "Swipes adjust Windows, even when minimized."
    } else if v.zones.is_some() {
        "Keep zones to preview your draft. Cancel or Esc discards these edits."
    } else if editing.pending.is_some() {
        "Apply changes to save your settings."
    } else {
        "Slide a finger along either edge to try it."
    };
    if let Some(c) = &v.calibration {
        data.count = c.samples.len() as i32;
        for (i, sample) in c.samples.iter().enumerate() {
            let (x,y) = sample.start();
            starts.push(Dot { x, y, number: (i+1).to_string().into() });
        }
        note = c.message.unwrap_or("Calibration stays in Preview. Apply changes to save.");
        data.proposed = match propose(c,s,editing.points) {
            Some((new,actual)) => {
                let edge = if editing.right { new.right } else { new.left };
                data.proposed_width = edge.width.into();
                let speed = ["Slowest","Slow","Normal","Fast","Fastest"][edge.sensitivity as usize - 1];
                format!("{}% → {}% wide · {speed} · {actual} points per swipe",current.width,edge.width)
            }
            None => "Swipe straight up or down in the marked edge.".into(),
        }.into();
    }
    let hold = if !s.hold { "" } else if v.live && !v.hold_available {
        "Pointer hold unavailable"
    } else if v.hold_ready {
        if v.live { "Holding pointer" } else { "Would hold pointer" }
    } else { "" };
    desk.set_hold_note(hold.into());
    desk.set_zone_note(v.zones.as_ref().or(v.layout.as_ref()).map(zone_message).unwrap_or_default().into());
    desk.set_starts(dots(starts));
    desk.set_contacts(dots(v.touches.iter().map(|p| Dot { x:p.x,y:p.y,number:SharedString::default() }).collect()));
    desk.set_data(data);
    desk.set_status(v.status.into());
    desk.set_error(if editing.error.is_empty() {
        v.command_error.or(v.error).unwrap_or("").into()
    } else { editing.error.as_str().into() });
    desk.set_note(v.feedback.unwrap_or(note).into());
}
