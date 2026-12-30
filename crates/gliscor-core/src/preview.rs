//! Both desktop Preview and replay consume the same contacts and produce the same snapshot.
use crate::calibration;
use crate::gesture::zones::{MediaPreview, ZonePreview, Zones};
use crate::gesture::{Action, Cancel, Edge, Frame, Gesture, Settings, Touch};
use serde::Serialize;
use std::collections::BTreeSet;
use std::time::Duration;

pub const INPUT_TIMEOUT: Duration = Duration::from_millis(250);

/// The common single-pad path needs no allocation. Only overlapping pads
/// need extra IDs, and each ID is removed by that pad's own clean lift.
#[derive(Default)]
pub struct ContactSources {
    owner: Option<usize>,
    others: BTreeSet<usize>,
}

pub enum Report {
    Accept,
    Ignore,
    Interrupt,
}

impl ContactSources {
    pub fn foreign_lift(&self, source: usize, frame: Option<&Frame>) -> bool {
        self.owner.is_some_and(|owner| owner != source) && frame.is_some_and(Frame::is_lift)
    }

    pub fn observe(&mut self, source: usize, frame: Option<&Frame>) -> Report {
        if self.foreign_lift(source, frame) {
            self.others.remove(&source);
            return Report::Ignore;
        }
        if frame.is_some_and(Frame::is_lift) {
            // Never pass a lift to the recognizer while another finger is
            // still down. Its continuation must not look like a new swipe.
            self.owner = self.others.pop_first();
            if self.owner.is_some() {
                return Report::Interrupt;
            }
        } else if *self.owner.get_or_insert(source) != source {
            self.others.insert(source);
            return Report::Interrupt;
        }
        Report::Accept
    }
}

#[derive(Clone, Serialize, PartialEq)]
pub struct Snapshot {
    pub settings: Settings,
    pub preview: Option<Settings>,
    pub calibration: Option<calibration::Calibration>,
    pub zones: Option<ZonePreview>,
    pub layout: Option<ZonePreview>,
    pub command_error: Option<&'static str>,
    pub preview_epoch: u64,
    pub feedback: Option<&'static str>,
    pub live: bool,
    pub status: &'static str,
    pub touches: Vec<Touch>,
    pub edge: Option<Edge>,
    pub volume: Option<i32>,
    pub brightness: Option<i32>,
    pub reading: bool,
    pub muted: bool,
    pub hold_available: bool,
    pub hold_ready: bool,
    pub recovery: bool,
    pub error: Option<&'static str>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            preview: None,
            calibration: None,
            zones: None,
            layout: None,
            command_error: None,
            preview_epoch: 0,
            feedback: None,
            live: false,
            status: "Waiting for touch",
            touches: vec![],
            edge: None,
            volume: Some(50),
            brightness: Some(50),
            error: None,
            muted: false,
            hold_available: false,
            hold_ready: false,
            recovery: false,
            reading: false,
        }
    }
}

impl Snapshot {
    pub(crate) fn active_zones(&mut self) -> Option<&mut ZonePreview> {
        self.zones.as_mut().or(self.layout.as_mut())
    }

    pub fn in_guide(&self) -> bool {
        self.calibration.is_some() || self.zones.is_some()
    }

    pub fn can_save_zones(&self, zones: Zones) -> bool {
        zones.is_empty()
            || zones == self.settings.zones
            || (!self.live && self.preview.is_some_and(|draft| draft.zones == zones))
    }

    pub fn level(&mut self, action: Action) -> &mut Option<i32> {
        match action {
            Action::Brightness => &mut self.brightness,
            Action::Volume => &mut self.volume,
            Action::Off => unreachable!("disabled actions produce no adjustments"),
        }
    }

    /// A timer may cross the hold threshold between two fresh reports.
    /// The corner is visible now, but only a clean lift can commit it.
    pub fn update_hold(&mut self, gesture: &mut Gesture, timestamp: u32) {
        if let Some(map) = self.active_zones() {
            if let Some(hold) = gesture.take_hold(timestamp) {
                map.show_corner(hold);
                self.feedback = None;
            }
        }
    }

    /// Cancel immediately, but keep displaying the last complete contact set.
    pub fn split_contact(&mut self, gesture: &mut Gesture) {
        *gesture = Gesture::Ignored(Cancel::MultipleContacts);
        self.edge = None;
        if let Some(zones) = self.active_zones() {
            zones.clear();
        }
        if let Some(session) = &mut self.calibration {
            session.interrupt("Second finger detected. Use one finger.");
        } else if !self.live {
            self.feedback = Some(Cancel::MultipleContacts.message());
        }
    }

    /// Only Live returns work for the desktop. Preview updates the simulated meters here.
    pub fn advance(&mut self, gesture: &mut Gesture, frame: Frame, timestamp: u32) -> Option<LiveAction> {
        let settings = self.preview.unwrap_or(self.settings);
        let (change, intent) = if let Some(zones) = self.active_zones() {
            let change = gesture.advance_zones(&frame, settings, zones, timestamp);
            (change, zones.pending.take())
        } else {
            (gesture.advance(&frame, settings), None)
        };
        self.touches = frame.touches;
        self.edge = gesture.edge();
        if matches!(gesture, Gesture::Ignored(Cancel::InvalidPosition)) {
            self.touches.clear();
        }
        if self.live {
            if let Some(intent) = intent {
                return Some(LiveAction::Command(intent));
            }
            return change.map(|(action, delta)| LiveAction::Level(action, delta));
        }
        self.feedback = match gesture {
            Gesture::Ignored(reason) => Some(reason.message()),
            Gesture::Choosing { .. } => Some("Swipe straight across or along the side"),
            _ => None,
        };
        if let Some((action, delta)) = change {
            let level = self.level(action);
            *level = Some((level.unwrap_or(50) + delta).clamp(0, 100));
        }
        None
    }
}

pub enum LiveAction {
    Level(Action, i32),
    Command(MediaPreview),
}
