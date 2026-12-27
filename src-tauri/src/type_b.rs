//! Assemble Linux Type B events for a single selected touchpad. No device I/O.
use crate::gesture::{Frame, Settings, Touch};
use crate::preview::Snapshot;
use crate::replay::Replay;

#[derive(Clone, Copy, Default)]
struct Slot {
    id: Option<u32>,
    x: Option<f32>,
    y: Option<f32>,
    non_finger: bool,
}

#[derive(Clone, Copy)]
pub enum Event {
    Slot(i32),
    TrackingId(i32),
    X(i32),
    Y(i32),
    ToolType(i32),
    /// SYN_REPORT with the adapter's current click and extra-finger state.
    Report {
        blocked: bool,
    },
    Dropped,
}

enum Update {
    Pending,
    Complete(Frame),
    /// Cancel immediately. No tap, lift or hold can be inferred from lost data.
    Cancel,
    /// The reader must check the device state before it can resume.
    QueryState,
}

#[derive(PartialEq, Eq)]
enum Sync {
    Ready,
    DiscardThroughReport,
    AwaitIdle,
    Detached,
}

/// State queried for one slot, including idle slots. On devices without
/// ABS_MT_TOOL_TYPE the reader supplies the kernel's default finger type (0).
#[derive(Clone, Copy)]
pub struct SlotState {
    pub tracking_id: i32,
    pub tool_type: i32,
    pub x: i32,
    pub y: i32,
}

struct Decoder {
    slots: Vec<Slot>,
    selected: usize,
    x: (i32, i32),
    y: (i32, i32),
    sync: Sync,
    blocked: bool,
}

fn normalize(value: i32, (min, max): (i32, i32)) -> Option<f32> {
    if !(min..=max).contains(&value) {
        return None;
    }
    // Convert before subtracting so even the full signed axis range is safe.
    Some(((f64::from(value) - f64::from(min)) / (f64::from(max) - f64::from(min))) as f32)
}

impl Decoder {
    fn new(count: usize, x: (i32, i32), y: (i32, i32)) -> Option<Self> {
        if !(1..=32).contains(&count) || x.0 >= x.1 || y.0 >= y.1 {
            return None;
        }
        Some(Self {
            slots: vec![Slot::default(); count],
            selected: 0,
            x,
            y,
            sync: Sync::AwaitIdle,
            blocked: false,
        })
    }

    /// Use a fresh device query. The current slot can be nonzero on attach.
    /// Never adopt an in-progress contact as the start of a fresh swipe.
    fn confirm_idle(&mut self, selected: i32, slots: &[SlotState], buttons_up: bool) -> bool {
        if self.sync != Sync::AwaitIdle
            || !(0..self.slots.len() as i32).contains(&selected)
            || slots.len() != self.slots.len()
            || slots.iter().any(|slot| slot.tracking_id != -1)
            || !buttons_up
        {
            return false;
        }
        // Position and tool type belong to the slot. A fresh query replaces
        // every cached value, including axes omitted from the next contact.
        for (slot, state) in self.slots.iter_mut().zip(slots) {
            *slot = Slot {
                id: None,
                x: normalize(state.x, self.x),
                y: normalize(state.y, self.y),
                non_finger: state.tool_type != 0,
            };
        }
        self.selected = selected as usize;
        self.blocked = false;
        self.sync = Sync::Ready;
        true
    }

    fn push(&mut self, event: Event) -> Update {
        if self.sync == Sync::Detached {
            return Update::Pending;
        }
        if matches!(event, Event::Dropped) {
            self.sync = Sync::DiscardThroughReport;
            return Update::Cancel;
        }
        if self.sync != Sync::Ready {
            if matches!(event, Event::Report { .. }) {
                self.sync = Sync::AwaitIdle;
                return Update::QueryState;
            }
            // A previous idle query cannot authorize the tail of this packet.
            self.sync = Sync::DiscardThroughReport;
            return Update::Pending;
        }

        let count = self.slots.len() as i32;
        let slot = &mut self.slots[self.selected];
        match event {
            Event::Slot(index) if (0..count).contains(&index) => {
                self.selected = index as usize;
            }
            Event::TrackingId(-1) => {
                // A replacement in the same report is not a clean lift.
                self.blocked |= slot.id.take().is_some();
            }
            Event::TrackingId(id) if id >= 0 => {
                if slot.id != Some(id as u32) {
                    self.blocked |= slot.id.is_some();
                    slot.id = Some(id as u32);
                }
            }
            Event::X(value) => slot.x = normalize(value, self.x),
            Event::Y(value) => slot.y = normalize(value, self.y),
            Event::ToolType(kind) => slot.non_finger = kind != 0,
            Event::Report { blocked } => return Update::Complete(self.frame(blocked)),
            _ => {
                self.sync = Sync::DiscardThroughReport;
                return Update::Cancel;
            }
        }
        Update::Pending
    }

    fn frame(&mut self, blocked: bool) -> Frame {
        let mut frame = Frame::default();
        for slot in &self.slots {
            let Some(id) = slot.id else { continue };
            if let (Some(x), Some(y), false) = (slot.x, slot.y, slot.non_finger) {
                frame.touches.push(Touch { id, x, y });
            } else {
                frame.touches.clear();
                self.blocked = true;
                frame.blocked = true;
                return frame;
            }
        }
        // Never reinterpret a remaining finger as a fresh swipe.
        if frame.touches.is_empty() && !blocked {
            self.blocked = false;
        }
        self.blocked |= blocked || frame.touches.len() > 1;
        frame.blocked = self.blocked;
        frame
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Pending,
    Refresh,
    QueryState,
}

/// One instance per open device. Use monotonic elapsed milliseconds for
/// reports, idle checks and timer ticks, all on the same reader.
pub struct TouchpadPreview {
    decoder: Decoder,
    replay: Replay,
}

impl TouchpadPreview {
    pub fn new(count: usize, x: (i32, i32), y: (i32, i32), settings: Settings) -> Result<Self, &'static str> {
        let decoder = Decoder::new(count, x, y).ok_or("Invalid touchpad slots or axis limits.")?;
        let replay = Replay::new(Settings { zones: Default::default(), ..settings })?;
        Ok(Self { decoder, replay })
    }

    pub fn snapshot(&self) -> &Snapshot {
        self.replay.snapshot()
    }

    /// Drain queued events before querying every slot at attach or after
    /// QueryState. Discard the query if a new packet arrived during the read.
    pub fn confirm_idle(&mut self, selected: i32, slots: &[SlotState], buttons_up: bool, now: u32) -> bool {
        if !self.replay.accepts_time(now) || !self.decoder.confirm_idle(selected, slots, buttons_up) {
            return false;
        }
        self.replay.receive(0, now, Some(Frame::default()));
        true
    }

    pub fn push(&mut self, event: Event, now: u32) -> Step {
        // A late axis change would otherwise leak into the next complete frame.
        let event = if self.replay.tick(now) { event } else { Event::Dropped };
        match self.decoder.push(event) {
            Update::Pending => return Step::Pending,
            Update::QueryState => return Step::QueryState,
            Update::Cancel => self.replay.interrupt(),
            Update::Complete(frame) => self.replay.receive(0, now, Some(frame)),
        }
        Step::Refresh
    }

    /// Silence may expire a contact, but cannot prove a lift.
    pub fn tick(&mut self, now: u32) {
        self.replay.tick(now);
    }

    /// Unplug, suspend and session loss permanently retire this reader.
    pub fn disconnect(&mut self) {
        self.decoder.sync = Sync::Detached;
        self.replay.interrupt();
    }
}

#[cfg(test)]
mod tests;
