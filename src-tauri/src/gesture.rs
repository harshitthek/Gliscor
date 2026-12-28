pub mod cursor;
pub mod zones;

use serde::{Deserialize, Serialize};
use zones::{Axis, Binding, Corner, CornerKind, Region, Segment, ZonePreview, Zones};

const SWIPE_TRAVEL: u8 = 4;
const TAP_MAX_MS: u32 = 220;
const HOLD_MS: u32 = 500;
const CORNER_SLOP: f32 = 0.012;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Volume,
    Brightness,
    #[default]
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeSettings<A = Action> {
    pub action: A,
    pub width: u8,
    pub sensitivity: u8,
    pub reverse: bool,
}

impl EdgeSettings {
    fn valid(self) -> bool {
        (6..=22).contains(&self.width) && (1..=5).contains(&self.sensitivity)
    }

    pub fn covers_motion(width: u8, inset: f32) -> bool {
        inset <= f32::from(width) / 100.0 + 0.025
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(default, skip_serializing_if = "Zones::is_empty")]
    pub zones: Zones,
    #[serde(default, skip_serializing_if = "cursor::CursorOptions::is_default")]
    pub cursor: cursor::CursorOptions,
    pub left: EdgeSettings,
    pub right: EdgeSettings,
    pub linked: bool,
    pub startup: bool,
    pub remember_live: bool,
    pub indicator: bool,
    pub typing_ms: u16,
    pub hold: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let left = EdgeSettings { action: Action::Volume, width: 12, sensitivity: 3, reverse: false };
        Self {
            left,
            right: EdgeSettings { action: Action::Brightness, ..left },
            linked: false,
            zones: Zones::default(),
            startup: false,
            remember_live: false,
            indicator: true,
            typing_ms: 0,
            hold: false,
            cursor: Default::default(),
        }
    }
}

impl Settings {
    pub fn valid(self) -> bool {
        let same_tuning = self.left.width == self.right.width
            && self.left.sensitivity == self.right.sensitivity
            && self.left.reverse == self.right.reverse;
        self.left.valid()
            && self.right.valid()
            && self.zones.valid()
            && self.typing_ms <= 1500
            && self.cursor.valid()
            && (!self.linked || same_tuning)
    }

    fn edge(self, edge: Edge) -> EdgeSettings {
        match edge {
            Edge::Left => self.left,
            Edge::Right => self.right,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Touch {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

#[derive(Default, Debug)]
pub struct Frame {
    pub touches: Vec<Touch>,
    pub blocked: bool,
}

impl Frame {
    pub fn is_lift(&self) -> bool {
        self.touches.is_empty() && !self.blocked
    }

    pub fn positions_valid(&self) -> bool {
        self.touches.iter().all(|p| (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cancel {
    Blocked,
    MultipleContacts,
    InvalidPosition,
    ChangedContact,
    Drift,
    Outside,
    Disabled,
    Typing,
    Reset,
}

impl Cancel {
    pub fn message(self) -> &'static str {
        match self {
            Self::Blocked => "Click or uncertain touch",
            Self::MultipleContacts => "Second finger detected",
            Self::Drift => "Moved sideways",
            Self::Outside => "Started outside the strip",
            Self::Disabled => "Edge disabled",
            Self::Typing => "Typing pause",
            Self::InvalidPosition | Self::ChangedContact | Self::Reset => "Lift to resume",
        }
    }
}

#[derive(Debug, Default)]
pub enum Gesture {
    #[default]
    Idle,
    Ignored(Cancel),
    Choosing {
        vertical: Region,
        horizontal: Region,
        start: Touch,
        corner_since: Option<u32>,
    },
    Held {
        id: u32,
    },
    Tracking {
        region: Region,
        start: Touch,
        steps: i32,
        active: bool,
    },
}

impl Gesture {
    pub fn edge(&self) -> Option<Edge> {
        match self {
            Self::Tracking { region, .. } => region.edge(),
            _ => None,
        }
    }

    pub fn advance(&mut self, frame: &Frame, settings: Settings) -> Option<(Action, i32)> {
        self.step(frame, settings, None, 0)
    }

    pub fn advance_zones(
        &mut self,
        frame: &Frame,
        settings: Settings,
        zones: &mut ZonePreview,
        timestamp: u32,
    ) -> Option<(Action, i32)> {
        zones.pending = None;
        if matches!(self, Self::Idle) && !frame.touches.is_empty() {
            zones.clear();
        }
        // A hold can light up at 500 ms. Wait for clean lift before committing
        // a corner action so a physical click during the hold still cancels it.
        let lifting = frame.touches.is_empty() && matches!(self, Self::Choosing { .. } | Self::Held { .. });
        let change = self.step(frame, settings, Some(&mut *zones), timestamp);
        if lifting && matches!(self, Self::Idle) && zones.corner.is_some() {
            zones.pending = zones.media;
        }
        zones.active = match self {
            Self::Tracking { region, .. } => zones.regions.iter().position(|r| *r == *region),
            _ => None,
        };
        if matches!(self, Self::Ignored(_)) {
            zones.clear();
        }
        change
    }

    fn track(region: Region, start: Touch) -> Self {
        Self::Tracking { region, start, steps: 0, active: false }
    }

    // Input reports and the Windows timer both use MSG.time. Ignore an older
    // queued timer and allow a real hold to straddle the 32-bit tick rollover.
    pub fn take_hold(&mut self, timestamp: u32) -> Option<Corner> {
        let Self::Choosing { vertical, horizontal, corner_since: Some(since), start } = self else {
            return None;
        };
        let elapsed = timestamp.wrapping_sub(*since);
        if !(HOLD_MS..=i32::MAX as u32).contains(&elapsed) {
            return None;
        }
        let corner = Corner { side: vertical.strip, end: horizontal.strip, kind: CornerKind::Hold };
        *self = Self::Held { id: start.id };
        Some(corner)
    }

    // Only touch-down can nominate a region. Crossing a split or entering a
    // strip later must never change the action for this contact.
    fn begin(start: Touch, regions: &[Region], corners: bool, timestamp: u32) -> Self {
        let (mut vertical, mut horizontal) = (None, None);
        let mut reason = Cancel::Outside;
        for &region in regions {
            if !region.contains(start) {
                continue;
            }
            if region.tuning.action == Binding::Level(Action::Off) {
                if region.axis == Axis::Vertical {
                    reason = Cancel::Disabled;
                }
                continue;
            }
            match region.axis {
                Axis::Vertical => vertical = Some(region),
                Axis::Horizontal => horizontal = Some(region),
            }
        }
        match (vertical, horizontal) {
            (Some(vertical), Some(horizontal)) => {
                Self::Choosing { vertical, horizontal, start, corner_since: corners.then_some(timestamp) }
            }
            (Some(region), None) | (None, Some(region)) => Self::track(region, start),
            _ => Self::Ignored(reason),
        }
    }

    fn step(
        &mut self,
        frame: &Frame,
        settings: Settings,
        mut zones: Option<&mut ZonePreview>,
        timestamp: u32,
    ) -> Option<(Action, i32)> {
        // Never publish part of a malformed set as a new one-finger gesture.
        if !frame.positions_valid() {
            *self = Self::Ignored(Cancel::InvalidPosition);
            return None;
        }
        if frame.blocked || frame.touches.len() > 1 {
            *self = Self::Ignored(if frame.touches.len() > 1 {
                Cancel::MultipleContacts
            } else {
                Cancel::Blocked
            });
            return None;
        }
        let Some(&touch) = frame.touches.first() else {
            if let Some(map) = zones {
                if let Some(hold) = self.take_hold(timestamp) {
                    map.show_corner(hold);
                } else if let Self::Choosing { vertical, horizontal, corner_since: Some(since), .. } = self {
                    if timestamp.wrapping_sub(*since) <= TAP_MAX_MS {
                        map.show_corner(Corner {
                            side: vertical.strip,
                            end: horizontal.strip,
                            kind: CornerKind::Tap,
                        });
                    }
                }
            }
            *self = Self::Idle;
            return None;
        };
        if matches!(self, Self::Idle) {
            *self = if let Some(map) = zones {
                Self::begin(touch, &map.regions, map.options.corners, timestamp)
            } else {
                Self::begin(
                    touch,
                    &[
                        Region::side(Edge::Left, Segment::Whole, settings.left),
                        Region::side(Edge::Right, Segment::Whole, settings.right),
                    ],
                    false,
                    timestamp,
                )
            };
            return None;
        }
        let contact = match self {
            Self::Held { id } => *id,
            Self::Choosing { start, .. } | Self::Tracking { start, .. } => start.id,
            Self::Ignored(_) | Self::Idle => return None,
        };
        if touch.id != contact {
            *self = Self::Ignored(Cancel::ChangedContact);
            return None;
        }
        // An overdue hold wins even if the next valid motion beats the timer.
        if let Some(map) = zones.as_deref_mut() {
            if let Some(hold) = self.take_hold(timestamp) {
                map.show_corner(hold);
                return None;
            }
        }
        if let Self::Choosing { vertical, horizontal, start, corner_since } = self {
            let dx = (touch.x - start.x).abs();
            let dy = (touch.y - start.y).abs();
            if dx.max(dy) > CORNER_SLOP {
                *corner_since = None;
            }
            if !EdgeSettings::covers_motion(vertical.tuning.width, vertical.inset(touch))
                && !EdgeSettings::covers_motion(horizontal.tuning.width, horizontal.inset(touch))
            {
                *self = Self::Ignored(Cancel::Drift);
                return None;
            }
            let region = if activates(dy, dx) {
                *vertical
            } else if activates(dx, dy) {
                *horizontal
            } else {
                return None;
            };
            *self = Self::track(region, *start);
        }
        let Self::Tracking { region, start, steps, active } = self else { return None };
        let tuning = region.tuning;
        let (along, across) = region.motion(*start, touch);
        if !EdgeSettings::covers_motion(tuning.width, region.inset(touch))
            || (!*active && across > 0.035 && across > along.abs())
        {
            *self = Self::Ignored(Cancel::Drift);
            return None;
        }
        // Count whole steps from touch-down, so splitting the same travel into more
        // reports cannot accumulate floating-point error or lose a fractional step.
        let travel = (along * 1_000_000.0).round() as i32;
        if !*active && !activates(along.abs(), across) {
            return None;
        }
        *active = true;
        let Binding::Level(action) = tuning.action else {
            zones?.swipe(tuning.action, travel, steps);
            return None;
        };
        let unit = [60_000, 45_000, 32_000, 24_000, 18_000][usize::from(tuning.sensitivity) - 1];
        let total = travel / unit;
        let moved = total - *steps;
        if moved == 0 {
            return None;
        }
        *steps = total;
        let delta = moved * if tuning.reverse { -2 } else { 2 };
        Some((action, delta))
    }
}

fn activates(along: f32, across: f32) -> bool {
    reaches(along, SWIPE_TRAVEL) && along >= 1.5 * across
}

fn reaches(distance: f32, percent: u8) -> bool {
    (distance * 1_000_000.0).round() >= f32::from(percent) * 10_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(x: f32, y: f32) -> Frame {
        Frame { touches: vec![Touch { id: 0, x, y }], blocked: false }
    }

    #[test]
    fn edges_direction_and_dead_zone() {
        for (x, action) in [
            (0.0, Action::Volume),
            (0.12, Action::Volume),
            (0.88, Action::Brightness),
            (1.0, Action::Brightness),
        ] {
            let mut g = Gesture::default();
            let s = Settings::default();
            assert_eq!(g.advance(&one(x, 0.5), s), None);
            assert_eq!(g.advance(&one(x, 0.47), s), None);
            assert_eq!(g.advance(&one(x, 0.4), s), Some((action, 6)));
            assert_eq!(g.advance(&one(x, 0.5), s), Some((action, -6)));
        }
    }

    #[test]
    fn crossing_from_middle_or_breaking_contact_requires_lift() {
        let s = Settings::default();
        let mut other = one(0.01, 0.51);
        other.touches[0].id = 1;
        let mut multi = one(0.01, 0.51);
        multi.touches.push(Touch { id: 1, x: 0.9, y: 0.1 });
        for interruption in
            [other, multi, one(0.5, 0.5), one(0.11, 0.5), Frame { blocked: true, ..Frame::default() }]
        {
            let mut g = Gesture::default();
            g.advance(&one(0.01, 0.5), s);
            assert_eq!(g.advance(&interruption, s), None);
            assert_eq!(g.advance(&one(0.01, 0.1), s), None);
            g.advance(&Frame::default(), s);
            g.advance(&one(0.5, 0.9), s);
            assert_eq!(g.advance(&one(0.01, 0.2), s), None);
            g.advance(&Frame::default(), s);
            g.advance(&one(0.01, 0.9), s);
            assert_eq!(g.advance(&one(0.01, 0.0), s), Some((Action::Volume, 56)));
        }
    }

    #[test]
    fn assignments_and_validation() {
        let mut s = Settings::default();
        s.left.action = Action::Off;
        s.right = EdgeSettings { action: Action::Volume, reverse: true, width: 22, sensitivity: 5 };
        let mut g = Gesture::Idle;
        g.advance(&one(0.0, 0.5), s);
        assert_eq!(g.advance(&one(0.0, 0.1), s), None);
        g.advance(&Frame::default(), s);
        g.advance(&one(0.8, 0.5), s);
        assert_eq!(g.advance(&one(0.8, 0.6), s), Some((Action::Volume, 10)));
        assert!(s.valid());
        for left in [false, true] {
            for width in [0, 5, 6, 22, 23, 255] {
                let mut changed = s;
                let side = if left { &mut changed.left } else { &mut changed.right };
                side.width = width;
                assert_eq!(changed.valid(), matches!(width, 6 | 22));
            }
            for sensitivity in [0, 1, 5, 6, 255] {
                let mut changed = s;
                let side = if left { &mut changed.left } else { &mut changed.right };
                side.sensitivity = sensitivity;
                assert_eq!(changed.valid(), matches!(sensitivity, 1 | 5));
            }
        }
        for raw in ["", "null", "{}"] {
            assert!(serde_json::from_str::<Settings>(raw).is_err());
        }
    }
}
