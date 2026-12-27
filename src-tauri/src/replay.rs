//! Deterministic Preview from normalized contact frames. No OS clock, configuration
//! file, or output queue is involved. Timestamps are elapsed milliseconds.
use crate::gesture::{zones::ZonePreview, Cancel, Frame, Gesture, Settings};
use crate::preview::{ContactSources, Report, Snapshot, INPUT_TIMEOUT};
use std::time::Duration;

pub struct Replay {
    view: Snapshot,
    gesture: Gesture,
    sources: ContactSources,
    last_report: Option<u32>,
    clock: Option<u32>,
}

impl Replay {
    pub fn new(settings: Settings) -> Result<Self, &'static str> {
        if !settings.valid() {
            return Err("Gesture settings are out of range.");
        }
        // A replay can use an existing layout without inheriting its desktop controls.
        let settings =
            Settings { startup: false, remember_live: false, hold: false, indicator: false, ..settings };
        let view = Snapshot {
            status: "Simulated Preview",
            settings,
            layout: (!settings.zones.is_empty()).then(|| ZonePreview::new(settings, settings.zones)),
            ..Snapshot::default()
        };
        Ok(Self {
            view,
            gesture: Gesture::Idle,
            sources: ContactSources::default(),
            last_report: None,
            clock: None,
        })
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.view
    }

    fn interrupt(&mut self) {
        self.gesture = Gesture::Ignored(Cancel::Reset);
        self.view.touches.clear();
        self.view.edge = None;
        self.view.feedback = Some(Cancel::Reset.message());
        if let Some(zones) = self.view.active_zones() {
            zones.clear();
        }
    }

    fn advance_clock(&mut self, timestamp: u32) -> bool {
        if self.clock.is_some_and(|last| timestamp.wrapping_sub(last) > i32::MAX as u32) {
            return false;
        }
        self.clock = Some(timestamp);
        if let Some(last) = self.last_report {
            let gap = timestamp.wrapping_sub(last);
            if Duration::from_millis(u64::from(gap)) >= INPUT_TIMEOUT {
                self.interrupt();
            }
        }
        true
    }

    /// Resolve a hold between reports, after expiring stale contacts.
    /// Older ticks and reports are ignored, including late lift events.
    pub fn tick(&mut self, timestamp: u32) -> bool {
        if !self.advance_clock(timestamp) {
            return false;
        }
        self.view.update_hold(&mut self.gesture, timestamp);
        true
    }

    /// None denotes a split multi-contact report. Every pad involved in an
    /// overlap must report its own clean lift before the next swipe.
    pub fn receive(&mut self, source: usize, timestamp: u32, frame: Option<Frame>) {
        if !self.advance_clock(timestamp) {
            return;
        }
        match self.sources.observe(source, frame.as_ref()) {
            Report::Ignore => return,
            Report::Interrupt => {
                self.interrupt();
                return;
            }
            Report::Accept => {}
        }
        let Some(frame) = frame else {
            // Bind an initial fragment, but never refresh the last complete report.
            self.last_report.get_or_insert(timestamp);
            self.view.split_contact(&mut self.gesture);
            return;
        };
        self.last_report = (!frame.is_lift()).then_some(timestamp);
        let output = self.view.advance(&mut self.gesture, frame, timestamp);
        debug_assert!(output.is_none());
    }
}

#[cfg(test)]
mod tests;
