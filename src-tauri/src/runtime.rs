mod calibration;
mod commands;
mod delivery;
mod levels;

use crate::gesture::zones::{ZonePreview, Zones};
use crate::gesture::{Action, Cancel, Edge, Frame, Gesture, Settings, Touch};
use crate::input::hud::Indicator;
use crate::lifecycle::Signals;
use crate::output::Outcome;
use delivery::{Delivery, Ticket, WRITE_INTERVAL};
use serde::Serialize;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const INPUT_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Clone, Serialize)]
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
    fn map(&mut self) -> Option<&mut ZonePreview> {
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

    fn level(&mut self, action: Action) -> &mut Option<i32> {
        match action {
            Action::Brightness => &mut self.brightness,
            Action::Volume => &mut self.volume,
            Action::Off => unreachable!("disabled actions produce no adjustments"),
        }
    }
}

#[derive(Default)]
pub struct Runtime {
    pub view: Snapshot,
    gesture: Gesture,
    gesture_source: Option<usize>,
    delivery: Delivery,
    commands: commands::Queue,
    levels: levels::Monitor,
    pub signals: Arc<Signals>,
    epoch: u64,
    last_report: Option<(Instant, u32)>,
    hold_report: Option<Instant>,
    hold_deadline: Option<Instant>,
    pointer_hook_installed: bool,
    last_key: Option<u32>,
    indicator: Option<(Instant, Indicator)>,
}

pub type Shared = Arc<Mutex<Runtime>>;

impl Runtime {
    fn cancel(&mut self, until_lift: bool) {
        self.gesture_source = None;
        self.commands.clear();
        if let Some(map) = &mut self.view.layout {
            map.clear();
        }
        if let Some(zones) = &mut self.view.zones {
            zones.clear();
        }
        if let Some(session) = &mut self.view.calibration {
            session.interrupt("Touch interrupted. Lift and try again.");
        }
        self.view.feedback = None;
        self.delivery.reset();
        self.gesture = if until_lift { Gesture::Ignored(Cancel::Reset) } else { Gesture::Idle };
        self.view.touches.clear();
        self.view.edge = None;
        self.indicator = None;
        self.last_report = None;
        self.hold_report = None;
        self.hold_deadline = None;
    }

    pub fn poll(&mut self, now: Instant) {
        let epoch = self.signals.epoch();
        if self.epoch != epoch {
            self.epoch = epoch;
            self.cancel(true);
            self.view.status = if Signals::paused(epoch) { "Input paused" } else { "Lift to resume" };
            self.view.error = None;
            if self.view.live {
                self.view.volume = None;
                self.view.brightness = None;
                self.view.muted = false;
            }
            self.refresh_levels();
        }
        if self.timed_out(now) {
            self.cancel(true);
            self.view.status = "Lift to resume";
        }
        self.retry_idle_levels(now);
    }

    fn timed_out(&self, now: Instant) -> bool {
        self.last_report.is_some_and(|(time, _)| now.duration_since(time) >= INPUT_TIMEOUT)
    }

    fn expire_stale_input(&mut self, timestamp: u32) {
        // A stalled message loop can deliver a whole queue in a few milliseconds.
        // Check gaps on the same clock as corner holds, ignoring older timers.
        let Some((_, last)) = self.last_report else { return };
        let gap = timestamp.wrapping_sub(last);
        if gap <= i32::MAX as u32 && Duration::from_millis(u64::from(gap)) >= INPUT_TIMEOUT {
            self.hold_report = None;
            // Zone gestures also use report time for taps and corner holds.
            if self.view.layout.is_some() || self.view.zones.is_some() {
                self.cancel(true);
                self.view.status = "Lift to resume";
            }
        }
    }

    pub fn input_tick(&mut self, now: Instant, timestamp: u32) {
        self.poll(now);
        self.expire_stale_input(timestamp);
        if let Some(map) = self.view.map() {
            if let Some(hold) = self.gesture.take_hold(timestamp) {
                map.show_corner(hold);
                self.view.feedback = None;
            }
        }
    }

    pub fn pointer_candidate(&self) -> bool {
        self.hold_deadline.is_some()
            && self.hold_report.is_some()
            && matches!(self.gesture, Gesture::Tracking { .. })
    }

    fn hold_ready(&self, now: Instant) -> bool {
        self.hold_deadline.is_some_and(|deadline| now >= deadline)
            && self.hold_report.is_some_and(|reported| now.duration_since(reported) < INPUT_TIMEOUT)
            && matches!(self.gesture, Gesture::Tracking { .. })
            && self.epoch == self.signals.epoch()
    }

    // An isolated pad can be configured in Preview without installing a hook.
    // Only the input thread can confirm that movement is actually intercepted.
    pub fn pointer_state(&mut self, isolated: bool, installed: bool) {
        let requested = self.view.live && self.view.settings.needs_pointer_hook();
        if requested && !isolated && self.pointer_candidate() {
            // Losing isolation releases this contact even if the mouse leaves again.
            self.hold_report = None;
        }
        self.view.hold_available = isolated && (!requested || installed);
        self.pointer_hook_installed = installed;
    }

    pub fn holding(&self, now: Instant) -> bool {
        self.view.live
            && self.view.settings.hold
            && self.view.hold_available
            && self.pointer_hook_installed
            && self.hold_ready(now)
    }

    pub fn snapshot(&self, now: Instant) -> Snapshot {
        let hold_ready = if self.view.live {
            self.holding(now)
        } else {
            self.gesture_settings().hold && self.hold_ready(now)
        };
        Snapshot { hold_ready, ..self.view.clone() }
    }

    pub fn key(&mut self, escape: bool, timestamp: u32) {
        if self.gesture_settings().typing_ms > 0 {
            self.last_key = Some(timestamp);
        }
        if escape {
            self.commands.clear();
            if matches!(
                self.gesture,
                Gesture::Tracking { .. } | Gesture::Choosing { .. } | Gesture::Held { .. }
            ) {
                self.cancel(true);
            }
        }
    }

    pub fn gesture_settings(&self) -> Settings {
        self.view.preview.unwrap_or(self.view.settings)
    }

    pub fn indicator(&self, now: Instant) -> Option<Indicator> {
        let (shown, value) = self.indicator?;
        (self.view.live
            && self.view.settings.indicator
            && now.duration_since(shown) < Duration::from_millis(1200))
        .then_some(value)
    }

    fn check_preview_request(
        &self,
        starting: bool,
        epoch: u64,
        deadline: u64,
        now: u64,
        focused: bool,
    ) -> Result<(), &'static str> {
        if self.view.live {
            return Err("Switch to Preview first.");
        }
        if epoch != self.view.preview_epoch || now >= deadline {
            return Err("Preview request expired. Try again.");
        }
        if starting && !focused {
            return Err("Focus Gliscor first.");
        }
        Ok(())
    }

    pub fn request_calibration(
        &mut self,
        side: Option<Edge>,
        epoch: u64,
        deadline: u64,
        now: u64,
        focused: bool,
    ) -> Result<(), &'static str> {
        self.check_preview_request(side.is_some(), epoch, deadline, now, focused)?;
        self.calibrate(side)
    }

    pub fn request_zones(
        &mut self,
        options: Option<Zones>,
        epoch: u64,
        deadline: u64,
        now: u64,
        focused: bool,
    ) -> Result<(), &'static str> {
        self.check_preview_request(options.is_some(), epoch, deadline, now, focused)?;
        if self.view.calibration.is_some() {
            return Err("Finish calibration first.");
        }
        if options.is_some_and(|z| !z.valid()) {
            return Err("Choose a supported shortcut.");
        }
        self.cancel(!matches!(self.gesture, Gesture::Idle));
        self.view.preview_epoch += 1;
        let settings = self.gesture_settings();
        self.view.zones = options.map(|z| ZonePreview::new(settings, z));
        Ok(())
    }

    pub fn lost_focus(&mut self) {
        // Invalidate requests that have not reached the runtime yet, even if
        // focus returns before the next UI poll.
        self.view.preview_epoch += 1;
        if self.view.in_guide() || self.view.layout.is_some() {
            self.view.calibration = None;
            self.view.zones = None;
            self.cancel(!matches!(self.gesture, Gesture::Idle));
        }
    }

    fn calibrate(&mut self, side: Option<Edge>) -> Result<(), &'static str> {
        if self.view.live {
            return Err("Calibration is only available in Preview.");
        }
        if self.view.zones.is_some() {
            return Err("Close the zone preview first.");
        }
        self.view.preview_epoch += 1;
        let until_lift = !self.view.touches.is_empty() || !matches!(self.gesture, Gesture::Idle);
        self.cancel(until_lift);
        self.view.calibration = side.map(|side| calibration::Calibration::new(side, until_lift));
        Ok(())
    }

    // The tray, startup and output workers always consult the applied settings.
    // Only the Preview recognizer can use the uncommitted edges.
    pub fn preview_settings(&mut self, draft: Option<Settings>) -> Result<(), &'static str> {
        if self.view.live {
            return Err("Switch to Preview before testing a draft.");
        }
        if self.view.in_guide() {
            return Err("Close the guide before editing.");
        }
        if draft.is_some_and(|s| !s.valid()) {
            return Err("Gesture settings are out of range.");
        }
        let old = self.gesture_settings();
        let new = draft.unwrap_or(self.view.settings);
        if (old.left, old.right, old.zones, old.hold, old.cursor)
            != (new.left, new.right, new.zones, new.hold, new.cursor)
        {
            self.cancel(!matches!(self.gesture, Gesture::Idle));
            self.view.layout = (!new.zones.is_empty()).then(|| ZonePreview::new(new, new.zones));
        }
        if new.typing_ms == 0 {
            self.last_key = None;
        }
        self.view.preview = draft;
        Ok(())
    }

    pub fn configure(&mut self, settings: Settings, live: bool) {
        self.cancel(!matches!(self.gesture, Gesture::Idle));
        self.view.preview = None;
        self.view.preview_epoch += 1;
        self.view.calibration = None;
        self.view.zones = None;
        self.view.layout = (!settings.zones.is_empty()).then(|| ZonePreview::new(settings, settings.zones));
        self.view.command_error = None;
        if live != self.view.live {
            self.view.volume = (!live).then_some(50);
            self.view.brightness = (!live).then_some(50);
            self.view.muted = false;
        }
        if settings.typing_ms == 0 {
            self.last_key = None;
        }
        self.view.error = None;
        self.view.settings = settings;
        self.view.live = live;
        self.refresh_levels();
    }

    pub fn receive(&mut self, input: Result<Frame, &'static str>, now: Instant) -> bool {
        self.receive_in_epoch(input, self.signals.epoch(), 0, now, Duration::ZERO)
    }

    pub fn receive_touchpad(
        &mut self,
        source: usize,
        frame: Option<Frame>,
        epoch: u64,
        timestamp: u32,
        tick: u32,
        now: Instant,
    ) -> bool {
        if epoch != self.signals.epoch() || Signals::paused(epoch) {
            return false;
        }
        if self.view.calibration.as_mut().is_some_and(|session| session.bind_source(source)) {
            // An already displayed proposal belongs to the previous pad.
            self.view.preview_epoch += 1;
            self.cancel(true);
        }
        if (self.view.zones.is_some() || self.view.layout.is_some() || self.gesture_settings().hold)
            && self.gesture_source.replace(source).is_some_and(|old| old != source)
        {
            // Two touchpads can report the same contact ID. Keep the user's
            // layout but never carry a pending command or hold across devices.
            self.cancel(true);
        }
        // MSG.time and the low 32 bits of system uptime wrap together.
        let age = Duration::from_millis(u64::from(tick.wrapping_sub(timestamp)));
        self.process_report(frame, epoch, timestamp, now, age)
    }

    #[cfg(test)]
    fn receive_report(&mut self, frame: Option<Frame>, epoch: u64, timestamp: u32, now: Instant) -> bool {
        self.process_report(frame, epoch, timestamp, now, Duration::ZERO)
    }

    // A hybrid pad can split one frame over several reports. Cancel as soon
    // as the second contact is known, but publish only complete contact sets.
    fn process_report(
        &mut self,
        frame: Option<Frame>,
        epoch: u64,
        timestamp: u32,
        now: Instant,
        age: Duration,
    ) -> bool {
        if let Some(frame) = frame {
            return self.receive_in_epoch(Ok(frame), epoch, timestamp, now, age);
        }
        self.poll(now);
        if self.epoch != epoch || Signals::paused(self.epoch) {
            return false;
        }
        // The first report of a new multi-finger contact can itself be split.
        // It must not cancel a command committed by the previous clean lift.
        if matches!(self.gesture, Gesture::Idle) {
            self.commands.begin();
        }
        self.gesture = Gesture::Ignored(Cancel::MultipleContacts);
        self.hold_deadline = None;
        if let Some(zones) = self.view.map() {
            zones.clear();
        }
        self.commands.cancel_contact();
        if let Some(session) = &mut self.view.calibration {
            session.interrupt("Second finger detected. Use one finger.");
        } else if !self.view.live {
            self.view.feedback = Some(Cancel::MultipleContacts.message());
        }
        self.delivery.end(true);
        self.view.edge = None;
        self.indicator = None;
        // Only a complete frame refreshes the timeout. A missing continuation
        // must still clear the last visible contacts after INPUT_TIMEOUT.
        false
    }

    fn receive_in_epoch(
        &mut self,
        input: Result<Frame, &'static str>,
        epoch: u64,
        timestamp: u32,
        now: Instant,
        age: Duration,
    ) -> bool {
        self.poll(now);
        if self.epoch != epoch || Signals::paused(self.epoch) {
            return false;
        }
        let frame = match input {
            Ok(frame) => frame,
            Err(message) => {
                self.cancel(true);
                self.view.status = message;
                return false;
            }
        };
        self.expire_stale_input(timestamp);
        let settings = self.gesture_settings();
        // Compare receipt times for the runtime watchdog. Only pointer hold
        // counts queue age. Once stale, it stays off until the next contact.
        let fresh = self.last_report.is_none() || self.hold_report.is_some();
        self.hold_report = (fresh && !frame.touches.is_empty() && age < INPUT_TIMEOUT).then(|| now - age);
        self.view.status = "Touchpad connected";
        self.last_report = (!frame.touches.is_empty()).then_some((now, timestamp));
        // Both the report and the last key use MSG.time.
        let typing = self.last_key.is_some_and(|t| timestamp.wrapping_sub(t) < u32::from(settings.typing_ms));
        if let Some(session) = &mut self.view.calibration {
            session.receive(&frame, typing);
            self.gesture = if frame.touches.is_empty() && !frame.blocked {
                Gesture::Idle
            } else {
                Gesture::Ignored(Cancel::Reset)
            };
            self.view.touches = frame.touches;
            return false;
        }
        if matches!(self.gesture, Gesture::Idle) && (!frame.touches.is_empty() || frame.blocked) {
            self.commands.begin();
            if typing && !frame.touches.is_empty() {
                self.gesture = Gesture::Ignored(Cancel::Typing);
            }
        }
        let mut intent = None;
        let change = if let Some(zones) = self.view.map() {
            let change = self.gesture.advance_zones(&frame, settings, zones, timestamp);
            intent = zones.pending.take();
            change
        } else {
            self.gesture.advance(&frame, settings)
        };
        if !self.view.live {
            match self.gesture {
                Gesture::Ignored(reason) => self.view.feedback = Some(reason.message()),
                Gesture::Choosing { .. } => {
                    self.view.feedback = Some("Swipe straight across or along the side")
                }
                Gesture::Tracking { .. } | Gesture::Idle | Gesture::Held { .. } => self.view.feedback = None,
            }
        }
        // Latch the first threshold crossing until lift, even across reversals.
        // The hook only compares timestamps and never waits for a timer or a write.
        if let (Gesture::Tracking { .. }, Some(reported)) = (&self.gesture, self.hold_report) {
            if self.hold_deadline.is_none() {
                self.hold_deadline = frame
                    .touches
                    .first()
                    .and_then(|&touch| self.gesture.cursor_delay(touch, settings.cursor))
                    .map(|ms| reported + Duration::from_millis(u64::from(ms)));
            }
        } else {
            self.hold_deadline = None;
        }
        self.view.touches = frame.touches;
        self.view.edge = self.gesture.edge();
        match self.gesture {
            Gesture::Idle => self.delivery.end(false),
            Gesture::Ignored(reason) => {
                self.commands.cancel_contact();
                self.delivery.end(true);
                self.indicator = None;
                if reason == Cancel::InvalidPosition {
                    self.view.touches.clear();
                }
            }
            Gesture::Tracking { .. } | Gesture::Choosing { .. } | Gesture::Held { .. } => {}
        }
        if let Some(intent) = intent {
            if self.view.live {
                self.queue_command(intent, now);
            }
            return false;
        }
        let Some((action, delta)) = change else { return false };
        if !self.view.live {
            let level = self.view.level(action);
            *level = Some((level.unwrap_or(50) + delta).clamp(0, 100));
            return false;
        }
        if !self.delivery.push(action, delta, now) {
            self.gesture = Gesture::Ignored(Cancel::Reset);
            self.view.edge = None;
            self.view.error = Some("System controls are busy. Lift your finger and retry.");
            return false;
        }
        true
    }

    fn target(&mut self, ticket: Ticket, start: i32, muted: bool, now: Instant) -> Option<i32> {
        self.poll(now);
        let value = self.delivery.target(ticket, start, now)?;
        self.indicator = Some((now, Indicator::pending(ticket.action, value, muted)));
        Some(value)
    }

    fn can_write(&mut self, ticket: Ticket, now: Instant) -> bool {
        self.poll(now);
        self.view.live && self.delivery.can_write(ticket, now)
    }

    fn complete(&mut self, ticket: Ticket, outcome: Outcome, now: Instant) {
        self.poll(now);
        if !self.delivery.finish(ticket, outcome != Outcome::Failed) {
            // A cancelled ticket may already have reached Windows. Discard
            // the old sample and read back without reviving its indicator.
            if outcome != Outcome::Skipped && self.view.live {
                self.levels.written(ticket.action);
                self.refresh_levels();
            }
            return;
        }
        if outcome == Outcome::Skipped {
            self.indicator = None;
            return;
        }
        self.levels.written(ticket.action);
        if ticket.action == Action::Brightness && outcome == Outcome::Unverified {
            // Keep the requested level pending in the HUD and the last measured
            // level in the window. A fresh idle sample resolves both.
            self.view.error = None;
            self.levels.defer_brightness(now);
            return;
        }
        let result = match outcome {
            Outcome::Level { value, observed_mute } => Some((value, observed_mute == Some(true))),
            _ => None,
        };
        if ticket.action == Action::Volume {
            self.view.muted = result.is_some_and(|(_, muted)| muted);
        }
        self.indicator = Some((now, Indicator::confirmed(ticket.action, result)));
        *self.view.level(ticket.action) = result.map(|(level, _)| level);
        if result.is_none() {
            self.refresh_levels();
        }
        self.view.error = match (outcome, ticket.action) {
            (Outcome::Unverified, _) => Some("Change applied. Windows did not report the new level."),
            (Outcome::Failed, Action::Brightness) => {
                Some("Could not set brightness on the built-in display.")
            }
            (Outcome::Failed, _) => Some("Could not adjust the default audio output."),
            _ => None,
        };
    }
}

pub fn start(shared: Shared) {
    levels::start(&shared);
    commands::start(&shared);
    // The queue holds one target per swipe. A single outstanding wake-up is enough.
    let (wake, ready) = mpsc::sync_channel::<()>(1);
    let control = shared.clone();
    std::thread::spawn(move || {
        let signals = control.lock().unwrap().signals.clone();
        let mut outputs = crate::output::Outputs::new(signals);
        while ready.recv().is_ok() {
            loop {
                let next = control.lock().unwrap().delivery.next(Instant::now());
                let Some(ticket) = next else { break };
                let outcome = outputs.as_mut().map_or(Outcome::Failed, |output| {
                    output.adjust(
                        ticket.action,
                        |start, muted| control.lock().unwrap().target(ticket, start, muted, Instant::now()),
                        || control.lock().unwrap().can_write(ticket, Instant::now()),
                    )
                });
                control.lock().unwrap().complete(ticket, outcome, Instant::now());
                std::thread::sleep(WRITE_INTERVAL);
            }
        }
    });
    std::thread::spawn(move || {
        let _ = crate::input::listen(shared.clone(), wake);
        shared.lock().unwrap().receive(Err("Touchpad input unavailable"), Instant::now());
    });
}

#[cfg(test)]
mod tests;
