use super::{Action, Edge, EdgeSettings, Settings, Touch};
use serde::{Deserialize, Serialize};

// Level targets and discrete commands must never share a delivery queue.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Binding {
    Level(Action),
    Media(Media),
    Shortcut { shortcut: Shortcut },
}

impl Default for Binding {
    fn default() -> Self {
        Self::Level(Action::Off)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Media {
    Tracks,
    PlayPause,
    Mute,
    Seek,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: u8,
}

impl Shortcut {
    pub fn valid(self) -> bool {
        // A single Ctrl or Alt chord, optionally with Shift. No raw scan codes,
        // system keys, bare text, Alt+F4 or Ctrl+Alt (AltGr).
        self.ctrl != self.alt
            && !(self.alt && self.key == 0x73)
            && matches!(self.key, 0x25..=0x28 | b'0'..=b'9' | b'A'..=b'Z' | 0x70..=0x7b)
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    Previous,
    Next,
    PlayPause,
    Mute,
    SeekBack,
    SeekForward,
    Shortcut(Shortcut),
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct MediaPreview {
    pub command: Command,
    pub count: u32,
}

// Off on a lower half keeps that whole side intact.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Zones {
    pub top: Binding,
    pub bottom: Binding,
    pub lower_left: Action,
    pub lower_right: Action,
    pub corners: bool,
}

impl Zones {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn valid(self) -> bool {
        [self.top, self.bottom].into_iter().all(|binding| match binding {
            Binding::Shortcut { shortcut } => shortcut.valid(),
            _ => true,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Strip {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Segment {
    Whole,
    Upper,
    Lower,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    Horizontal,
    Vertical,
}

// The UI draws these integer percentages directly. In particular the right
// and bottom cutoffs are evaluated as (100 - width) / 100, not 1 - width/100.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Region {
    pub strip: Strip,
    pub segment: Segment,
    pub axis: Axis,
    pub x: u8,
    pub y: u8,
    pub width: u8,
    pub height: u8,
    pub tuning: EdgeSettings<Binding>,
}

impl Region {
    pub fn side(edge: Edge, segment: Segment, tuning: EdgeSettings) -> Self {
        let (strip, x) = match edge {
            Edge::Left => (Strip::Left, 0),
            Edge::Right => (Strip::Right, 100 - tuning.width),
        };
        let (y, height) = match segment {
            Segment::Whole => (0, 100),
            Segment::Upper => (0, 50),
            Segment::Lower => (50, 50),
        };
        let EdgeSettings { action, width, sensitivity, reverse } = tuning;
        let tuning = EdgeSettings { action: Binding::Level(action), width, sensitivity, reverse };
        Self { strip, segment, axis: Axis::Vertical, x, y, width: tuning.width, height, tuning }
    }

    fn horizontal(strip: Strip, action: Binding) -> Self {
        let height = 12;
        Self {
            strip,
            segment: Segment::Whole,
            axis: Axis::Horizontal,
            x: 0,
            y: if strip == Strip::Top { 0 } else { 100 - height },
            width: 100,
            height,
            tuning: EdgeSettings { action, width: height, sensitivity: 3, reverse: false },
        }
    }

    pub fn contains(self, p: Touch) -> bool {
        let fraction = |percent: u8| f32::from(percent) / 100.0;
        p.x >= fraction(self.x)
            && p.x <= fraction(self.x + self.width)
            && p.y >= fraction(self.y)
            && p.y <= fraction(self.y + self.height)
            && !(self.segment == Segment::Upper && p.y >= 0.5)
    }

    pub fn edge(self) -> Option<Edge> {
        match self.strip {
            Strip::Left => Some(Edge::Left),
            Strip::Right => Some(Edge::Right),
            Strip::Top | Strip::Bottom => None,
        }
    }

    pub fn inset(self, p: Touch) -> f32 {
        match self.strip {
            Strip::Left => p.x,
            Strip::Right => 1.0 - p.x,
            Strip::Top => p.y,
            Strip::Bottom => 1.0 - p.y,
        }
    }

    // Signed travel along the strip and unsigned travel across it.
    pub fn motion(self, start: Touch, p: Touch) -> (f32, f32) {
        let (dx, dy) = (p.x - start.x, start.y - p.y);
        match self.axis {
            Axis::Vertical => (dy, dx.abs()),
            Axis::Horizontal => (dx, dy.abs()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CornerKind {
    Tap,
    Hold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Corner {
    pub side: Strip,
    pub end: Strip,
    pub kind: CornerKind,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ZonePreview {
    pub options: Zones,
    pub regions: Vec<Region>,
    pub active: Option<usize>,
    pub corner: Option<Corner>,
    pub media: Option<MediaPreview>,
    // Only the new steps from this report. The UI count survives lift.
    #[serde(skip)]
    pub(crate) pending: Option<MediaPreview>,
}

impl ZonePreview {
    pub fn new(settings: Settings, options: Zones) -> Self {
        let mut regions = Vec::with_capacity(6);
        for (edge, lower) in [(Edge::Left, options.lower_left), (Edge::Right, options.lower_right)] {
            let tuning = settings.edge(edge);
            if lower == Action::Off {
                regions.push(Region::side(edge, Segment::Whole, tuning));
            } else {
                regions.push(Region::side(edge, Segment::Upper, tuning));
                regions.push(Region::side(edge, Segment::Lower, EdgeSettings { action: lower, ..tuning }));
            }
        }
        regions.push(Region::horizontal(Strip::Top, options.top));
        regions.push(Region::horizontal(Strip::Bottom, options.bottom));
        Self { options, regions, active: None, corner: None, media: None, pending: None }
    }

    // Only enabled strips can enter Gesture::Choosing. A lower split may
    // meet the bottom strip without meeting the top one.
    pub fn has_overlap(&self) -> bool {
        self.regions.iter().any(|r| {
            r.axis == Axis::Horizontal
                && r.tuning.action != Binding::default()
                && self.regions.iter().any(|side| {
                    side.axis == Axis::Vertical
                        && side.tuning.action != Binding::default()
                        && r.y < side.y + side.height
                        && side.y < r.y + r.height
                })
        })
    }

    pub fn active_corners(&self) -> bool {
        self.options.corners && self.has_overlap()
    }

    pub fn show_corner(&mut self, corner: Corner) {
        self.corner = Some(corner);
        let command = match corner.kind {
            CornerKind::Tap => Command::PlayPause,
            CornerKind::Hold => Command::Mute,
        };
        self.media = Some(MediaPreview { command, count: 1 });
    }

    pub(super) fn swipe(&mut self, binding: Binding, travel: i32, steps: &mut i32) {
        // Count from the last complete 16% step. Reversing consumes the
        // unfinished travel before it can earn a step in the other direction.
        const STEP: i32 = 160_000;
        let command = match binding {
            Binding::Media(Media::Tracks) => {
                let moved = (travel - *steps * STEP) / STEP;
                if moved == 0 {
                    return;
                }
                *steps += moved;
                let command = if moved > 0 { Command::Next } else { Command::Previous };
                let previous = self.media.filter(|m| m.command == command).map_or(0, |m| m.count);
                self.media = Some(MediaPreview { command, count: previous + moved.unsigned_abs() });
                self.pending = Some(MediaPreview { command, count: moved.unsigned_abs() });
                return;
            }
            Binding::Media(Media::PlayPause) => Command::PlayPause,
            Binding::Media(Media::Mute) => Command::Mute,
            Binding::Media(Media::Seek) if travel < 0 => Command::SeekBack,
            Binding::Media(Media::Seek) => Command::SeekForward,
            Binding::Shortcut { shortcut } => Command::Shortcut(shortcut),
            Binding::Level(_) => return,
        };
        if *steps == 0 && travel.abs() >= STEP {
            *steps = 1;
            self.media = Some(MediaPreview { command, count: 1 });
            self.pending = self.media;
        }
    }

    pub fn clear(&mut self) {
        self.active = None;
        self.corner = None;
        self.media = None;
        self.pending = None;
    }
}

#[cfg(test)]
mod tests;
