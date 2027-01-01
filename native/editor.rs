//! Local edits are independent from the settings used by the Live workers.
use crate::gesture::zones::{Binding, Media, Shortcut, Zones};
use crate::gesture::{Action, Edge, EdgeSettings, Settings};
use crate::runtime::{Shared, Snapshot};
use crate::{config, session};
use gliscor_core::calibration::Calibration;
use std::time::Instant;

pub struct Storage {
    pub file: config::Config,
    pub program: auto_launch::AutoLaunch,
}

#[derive(Default)]
pub struct Editing {
    pub state: Shared,
    pub background: crate::background::Mode,
    pub resumable: bool,
    pub retry_pause: bool,
    pub storage: Option<Storage>,
    pub right: bool,
    pub modal: &'static str,
    pub error: String,
    pub points: i32,
    pub trial: Option<Edge>,
    pub both: bool,
    pub chord: Option<Shortcut>,
    pub focused: bool,
    pub before_dialog: Option<Settings>,
    pub pending: Option<Settings>,
    pub(crate) drag: Option<Settings>,
}

// The first item in the selector is "Choose a key".
pub fn keys() -> impl Iterator<Item = u8> {
    std::iter::once(0).chain(b'A'..=b'Z').chain(b'0'..=b'9').chain(0x25..=0x28).chain(0x70..=0x7b)
}

// The zone menus put Off or Unsplit first, before Volume and Brightness.
fn zone_action(n: i32) -> Action {
    match n {
        1 => Action::Volume,
        2 => Action::Brightness,
        _ => Action::Off,
    }
}

pub fn binding(n: i32) -> Binding {
    match n {
        3 => Binding::Media(Media::Tracks),
        4 => Binding::Media(Media::PlayPause),
        5 => Binding::Media(Media::Mute),
        6 => Binding::Media(Media::Seek),
        _ => Binding::Level(zone_action(n)),
    }
}

pub fn index(b: Binding) -> i32 {
    (0..7).find(|&n| binding(n) == b).unwrap_or(7)
}

fn tune(s: &mut Settings, right: bool, edit: impl FnOnce(&mut EdgeSettings)) {
    let (side, other) = if right { (&mut s.right, &mut s.left) } else { (&mut s.left, &mut s.right) };
    edit(side);
    if s.linked {
        *other = EdgeSettings { action: other.action, ..*side };
    }
}

pub fn calibration_width(guide: &Calibration) -> Option<u8> {
    if guide.samples.len() != 3 {
        return None;
    }
    let right = guide.side == Edge::Right;
    let minimum = guide.samples.iter().map(|s| s.min_width()).max()?;
    (minimum..=22).find(|&width| {
        guide.samples.iter().all(|s| {
            let (x, _) = s.start();
            if right {
                x >= f32::from(100 - width) / 100.0
            } else {
                x <= f32::from(width) / 100.0
            }
        })
    })
}

pub fn propose(guide: &Calibration, settings: Settings, points: i32) -> Option<(Settings, i32)> {
    if !(1..=50).contains(&points) {
        return None;
    }
    let width = calibration_width(guide)?;
    let right = guide.side == Edge::Right;
    let original = if right { settings.right } else { settings.left };
    let mut distances =
        guide.samples.iter().map(|s| (s.travel() * 1_000_000.0).round() as i32).collect::<Vec<_>>();
    distances.sort_unstable();
    let amount =
        |speed: u8| 2 * (distances[1] / [60_000, 45_000, 32_000, 24_000, 18_000][speed as usize - 1]);
    let speed = (1..=5).fold(original.sensitivity, |best, v| {
        if (amount(v) - points).abs() < (amount(best) - points).abs() {
            v
        } else {
            best
        }
    });
    let mut next = settings;
    if (width, speed) != (original.width, original.sensitivity) {
        next.linked = false;
        tune(&mut next, right, |t| {
            t.width = width;
            t.sensitivity = speed;
        });
    }
    Some((next, amount(speed)))
}

impl Editing {
    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().snapshot(Instant::now())
    }

    fn change(&mut self, s: Settings) -> Result<(), String> {
        if !s.valid() {
            return Err("Invalid gesture settings.".into());
        }
        let mut rt = self.state.lock().unwrap();
        let draft = (s != rt.view.settings).then_some(s);
        if !rt.view.live {
            rt.preview_settings(draft)?;
        }
        self.pending = draft;
        Ok(())
    }

    pub fn can_unload(&self) -> bool {
        self.pending.is_none()
            && self.drag.is_none()
            && self.modal.is_empty()
            && self.trial.is_none()
            && self.chord.is_none()
            && !self.snapshot().in_guide()
    }

    pub fn tray_pause(&mut self) -> Result<(), String> {
        let live = self.snapshot().live;
        let enabled = self.background.kind != crate::background::Kind::Off;
        if enabled && self.resumable && !live {
            let epoch = self.state.lock().unwrap().signals.epoch();
            if !self.can_unload() || crate::lifecycle::Signals::paused(epoch) {
                return Err("Return to Gliscor and finish editing before resuming Live.".into());
            }
            return self.mode(true);
        }
        // Preview on launch cannot be toggled into Live by a global shortcut.
        let result = self.act("pause", 0);
        // A failed pause write must be retried in Preview, never as a resume.
        self.resumable = enabled && live && result.is_ok() && !self.snapshot().live;
        result
    }

    fn mode(&mut self, live: bool) -> Result<(), String> {
        let _lock = self.storage.as_ref().map(|s| s.file.lock.lock().unwrap());
        let result = session::change_mode(&self.state, live, |settings, mode| {
            if let Some(s) = &self.storage {
                s.file.save(settings, mode, false)
            } else {
                Ok(())
            }
        });
        // A failed remembered-mode write leaves Live entry pending. Keep the
        // explicit Resume action available so the user can retry it.
        if !live || result.is_ok() {
            self.resumable = false;
            self.retry_pause = result.is_err();
        }
        // Pausing takes effect before the startup preference is persisted.
        // Restore the displayed draft even if that write failed.
        if !live {
            let mut rt = self.state.lock().unwrap();
            if !rt.view.live && !rt.view.in_guide() {
                let restored = rt.preview_settings(self.pending);
                self.trial = None;
                result?;
                return restored.map_err(String::from);
            }
        }
        result?;
        self.trial = None;
        Ok(())
    }

    fn zones(&self, v: &Snapshot, zones: Option<Zones>) -> Result<(), String> {
        // All guide requests are synchronous on the UI thread. No pending IPC.
        let zones = zones.map(|mut z| {
            // Removing the last horizontal action also removes its corners.
            if z.top == binding(0) && z.bottom == binding(0) {
                z.corners = false;
            }
            z
        });
        self.state.lock().unwrap().request_zones(zones, v.preview_epoch, 1, 0, self.focused)?;
        Ok(())
    }

    fn calibrate(&self, v: &Snapshot, edge: Option<Edge>) -> Result<(), String> {
        self.state.lock().unwrap().request_calibration(edge, v.preview_epoch, 1, 0, self.focused)?;
        Ok(())
    }

    pub fn shortcut(&mut self, shortcut: Shortcut) -> Result<(), String> {
        if !shortcut.valid() {
            return Err("Use Ctrl or Alt with a supported key. Alt+F4 is reserved.".into());
        }
        let v = self.snapshot();
        let mut z = v.zones.as_ref().ok_or("The zone editor is closed.")?.options;
        match self.modal {
            "top-key" => z.top = Binding::Shortcut { shortcut },
            "bottom-key" => z.bottom = Binding::Shortcut { shortcut },
            _ => return Err("Choose a strip first.".into()),
        }
        self.zones(&v, Some(z))?;
        self.chord = None;
        self.modal = "";
        Ok(())
    }

    pub fn focus(&mut self, focused: bool) {
        self.focused = focused;
        if focused {
            self.state.lock().unwrap().refresh_levels();
        } else {
            self.state.lock().unwrap().lost_focus();
            if let Some(side) = self.trial {
                self.right = side == Edge::Right;
            }
            if self.chord.take().is_some() {
                self.modal = "";
            }
            if let Some(previous) = self.drag.take() {
                if let Err(error) = self.change(previous) {
                    self.error = error;
                }
            }
        }
    }

    pub fn act(&mut self, name: &str, n: i32) -> Result<(), String> {
        let v = self.snapshot();
        let mut s = self.pending.unwrap_or(v.settings);
        if name == "cancel" {
            if let Some(before) = self.drag.take() {
                return self.change(before);
            }
            match self.modal {
                "settings" => {
                    let old = self.before_dialog.take().unwrap_or(v.settings);
                    self.change(old)?;
                }
                "" if v.zones.is_some() => self.zones(&v, None)?,
                "" if v.calibration.is_some() => {
                    self.calibrate(&v, None)?;
                    if let Some(side) = self.trial {
                        self.right = side == Edge::Right;
                    }
                }
                _ => {}
            }
            self.modal = "";
            self.chord = None;
            return Ok(());
        }
        if self.drag.is_some() && !matches!(name, "release" | "move" | "undo-drag" | "pause") {
            return Ok(());
        }
        if name == "pause" {
            if let Some(previous) = self.drag.take() {
                self.pending = (previous != v.settings).then_some(previous);
            }
            // Retry the remembered-mode write even if a previous pause took
            // effect in memory but failed on disk.
            return self.mode(false);
        }
        if name == "mode" {
            if !self.modal.is_empty() || v.in_guide() || (n == 1 && (v.recovery || self.pending.is_some())) {
                return Ok(());
            }
            if n == 0 {
                self.resumable = false;
            }
            if v.live != (n == 1) || (n == 0 && self.retry_pause) {
                self.mode(n == 1)?;
            }
            return Ok(());
        }
        if name == "apply" {
            if v.in_guide() || (v.recovery && self.modal != "settings") {
                return Err("Review settings first.".into());
            }
            self.background.check(s)?;
            if let Some(storage) = &self.storage {
                session::save_settings(s, v.recovery, &storage.program, &self.state, &storage.file)?;
            } else {
                // The fixture uses only the in-memory recognizer.
                self.state.lock().unwrap().configure(s, v.live);
            }
            self.retry_pause = false;
            self.pending = None;
            self.trial = None;
            self.modal = "";
            self.before_dialog = None;
            return Ok(());
        }
        if let Some(map) = &v.zones {
            let mut z = map.options;
            if let Some(mut key) = self.chord {
                match name {
                    "modifier" => {
                        key.ctrl = n == 0;
                        key.alt = n != 0;
                    }
                    "shift" => key.shift = !key.shift,
                    "key" => key.key = keys().nth(n as usize).ok_or("Unsupported key.")?,
                    "confirm-key" => return self.shortcut(key),
                    "clear-key" => {
                        if self.modal == "top-key" {
                            z.top = binding(0);
                        } else {
                            z.bottom = binding(0);
                        }
                        self.zones(&v, Some(z))?;
                        self.chord = None;
                        self.modal = "";
                        return Ok(());
                    }
                    _ => return Ok(()),
                }
                self.chord = Some(key);
                return Ok(());
            }
            if (name == "shortcut" && !matches!(n, 0 | 1))
                || (name == "binding" && !matches!(n, 0..=7 | 10..=17 | 20..=22 | 30..=32))
            {
                return Err("Unknown zone action.".into());
            }
            if name == "shortcut" || (name == "binding" && matches!(n, 7 | 17)) {
                let top = n == 0 || n == 7;
                self.modal = if top { "top-key" } else { "bottom-key" };
                self.chord = Some(match if top { z.top } else { z.bottom } {
                    Binding::Shortcut { shortcut } => shortcut,
                    _ => Shortcut { key: 0, ctrl: true, alt: false, shift: false },
                });
                return Ok(());
            }
            match name {
                "binding" => match n / 10 {
                    0 => z.top = binding(n % 10),
                    1 => z.bottom = binding(n % 10),
                    2 => z.lower_left = zone_action(n % 10),
                    3 => z.lower_right = zone_action(n % 10),
                    _ => return Err("Unknown zone.".into()),
                },
                "corners" => z.corners = !z.corners,
                "keep" => {
                    self.zones(&v, None)?;
                    s.zones = z;
                    return self.change(s);
                }
                _ => return Ok(()),
            }
            return self.zones(&v, Some(z));
        }
        if name == "done" {
            self.trial = None;
            return Ok(());
        }
        if name == "other" && self.trial.is_some() {
            let right = self.trial == Some(Edge::Left);
            self.calibrate(&v, Some(if right { Edge::Right } else { Edge::Left }))?;
            self.right = right;
            self.points = 10;
            return Ok(());
        }
        if name == "calibrate" {
            self.points = 10;
            return self.calibrate(&v, Some(if self.right { Edge::Right } else { Edge::Left }));
        }
        if let Some(c) = &v.calibration {
            if name == "points" {
                self.points = n;
            }
            if name != "keep" {
                return Ok(());
            }
            let (next, _) = propose(c, s, self.points).ok_or("Finish all three swipes first.")?;
            self.calibrate(&v, None)?;
            self.change(next)?;
            self.both = self.trial.is_some_and(|side| side != c.side);
            self.trial = Some(c.side);
            return Ok(());
        }
        match name {
            "side" => {
                self.right = n == 1;
                return Ok(());
            }
            "drag" => {
                self.right = n == 1;
                self.drag = Some(s);
                return Ok(());
            }
            "release" => {
                self.drag = None;
                return Ok(());
            }
            "undo-drag" => {
                if let Some(previous) = self.drag.take() {
                    return self.change(previous);
                }
                return Ok(());
            }
            "move" if self.drag.is_none() => return Ok(()),
            "settings" => {
                self.before_dialog = self.pending;
                self.modal = "settings";
                return Ok(());
            }
            "help" => {
                self.modal = "help";
                return Ok(());
            }
            "left-action" | "right-action" => {
                // ActionPicker lists Volume, Brightness and Disabled in that order.
                let a = match n {
                    0 => Action::Volume,
                    1 => Action::Brightness,
                    2 => Action::Off,
                    _ => return Err("Unknown edge action.".into()),
                };
                self.right = name == "right-action";
                if a == (if self.right { s.right } else { s.left }).action {
                    return Ok(());
                }
                tune(&mut s, self.right, |t| t.action = a);
            }
            "zones" => return self.zones(&v, Some(s.zones)),
            "left-width" | "right-width" | "move" | "width" => {
                if name.ends_with("-width") {
                    self.right = name == "right-width";
                }
                tune(&mut s, self.right, |t| t.width = n.clamp(6, 22) as u8);
            }
            "speed" => tune(&mut s, self.right, |t| t.sensitivity = n.clamp(1, 5) as u8),
            "reverse" => tune(&mut s, self.right, |t| t.reverse = !t.reverse),
            "link" => {
                s.linked = !s.linked;
                tune(&mut s, self.right, |_| {});
            }
            "swap" => std::mem::swap(&mut s.left.action, &mut s.right.action),
            "reset" => {
                let mut next = s;
                next.linked = false;
                tune(&mut next, self.right, |t| {
                    *t = EdgeSettings { action: t.action, ..Settings::default().left }
                });
                if (next.left, next.right) != (s.left, s.right) {
                    s = next;
                }
            }
            "defaults" => s = Settings::default(),
            "discard" => s = v.settings,
            "indicator" => s.indicator = !s.indicator,
            "hold" => s.hold = !s.hold,
            "typing" => s.typing_ms = n.clamp(0, 1500) as u16,
            "remember" => s.remember_live = !s.remember_live,
            "startup" => s.startup = !s.startup,
            "reset-hold" => s.cursor = Default::default(),
            "horizontal" => s.cursor.horizontal = !s.cursor.horizontal,
            _ => {
                let side = if name.starts_with("l-") { &mut s.cursor.left } else { &mut s.cursor.right };
                match name {
                    "l-distance" | "r-distance" => side.travel = n.clamp(0, 20) as u8,
                    "l-delay" | "r-delay" => side.delay_ms = n.clamp(0, 500) as u16,
                    "l-hold" | "r-hold" => side.enabled = !side.enabled,
                    _ => return Err(format!("Unknown control {name}")),
                }
            }
        }
        if self.modal != "settings" {
            self.trial = None;
        }
        self.change(s)
    }
}
