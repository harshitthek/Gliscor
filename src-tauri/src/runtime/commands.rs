use super::{Action, Gesture, Runtime, Shared};
use crate::gesture::zones::{Command, MediaPreview};
use crate::output::commands::{self, Destination};
use std::{
    collections::VecDeque,
    sync::mpsc,
    time::{Duration, Instant},
};

const MAX_AGE: Duration = Duration::from_millis(500);
const MAX_PENDING: usize = 16;
const EXPIRED: &str = "Action expired. Try the gesture again.";

#[derive(Clone, Copy)]
struct Job {
    id: u64,
    contact: u64,
    target: Destination,
    command: Command,
    expires: Instant,
}

#[derive(Default)]
pub(super) struct Queue {
    jobs: VecDeque<Job>,
    wake: Option<mpsc::SyncSender<()>>,
    foreground: Option<Destination>,
    contact_target: Option<Destination>,
    input_delay: Duration,
    contact: u64,
    serial: u64,
    // Keep a partial failure visible through the rest of that swipe.
    error_contact: Option<u64>,
}

impl Queue {
    pub(super) fn begin(&mut self) {
        self.contact = self.contact.wrapping_add(1);
        self.contact_target = self.foreground;
    }

    pub(super) fn clear(&mut self) {
        self.contact_target = None;
        self.jobs.clear();
    }

    pub(super) fn cancel_contact(&mut self) {
        self.jobs.retain(|job| job.contact != self.contact);
    }

    // A continuous level can replace its target. Each command needs its own
    // place in the queue, including steps reported in a single HID frame.
    fn push(&mut self, intent: MediaPreview, now: Instant) -> Result<(), &'static str> {
        // A later foreground sample can invalidate a contact, never redirect it.
        let target = self.contact_target.ok_or("No active window for this action.")?;
        if self.foreground != Some(target) {
            return Err("Window changed. Lift and try again.");
        }
        let remaining = MAX_AGE.saturating_sub(self.input_delay);
        if remaining.is_zero() {
            return Err(EXPIRED);
        }
        if intent.count == 0 || intent.count as usize > MAX_PENDING - self.jobs.len() {
            return Err("Too many pending actions. Lift and try again.");
        }
        for _ in 0..intent.count {
            self.serial = self.serial.wrapping_add(1);
            self.jobs.push_back(Job {
                id: self.serial,
                contact: self.contact,
                target,
                command: intent.command,
                expires: now + remaining,
            });
        }
        if let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
        Ok(())
    }

    fn expire(&mut self, now: Instant) -> Option<u64> {
        let mut last = None;
        self.jobs.retain(|job| {
            if now < job.expires {
                return true;
            }
            last = Some(job.contact);
            false
        });
        last
    }
}

impl Runtime {
    // The input thread samples focus on reports and timer ticks. The worker
    // checks it again after slow player or audio queries, just before delivery.
    pub fn foreground(&mut self, target: Option<Destination>) {
        if self.commands.foreground != target {
            self.commands.foreground = target;
            if self.view.live && self.view.layout.is_some() {
                self.cancel(!matches!(self.gesture, Gesture::Idle));
            }
        }
    }

    pub fn input_context(&mut self, message_age_ms: u32) {
        if self.view.live && self.view.layout.is_some() {
            self.foreground(commands::foreground());
            // A report already spent part of its budget in the Windows message queue.
            self.commands.input_delay = Duration::from_millis(u64::from(message_age_ms));
            if self.commands.input_delay >= MAX_AGE {
                self.cancel(true);
                self.command_error(self.commands.contact, EXPIRED);
            }
        }
    }

    fn command_error(&mut self, contact: u64, message: &'static str) {
        if self.commands.error_contact.is_some_and(|failed| failed > contact) {
            return;
        }
        self.commands.error_contact = Some(contact);
        self.view.command_error = Some(message);
    }

    fn expire_commands(&mut self, now: Instant) {
        if let Some(contact) = self.commands.expire(now) {
            self.command_error(contact, EXPIRED);
        }
    }

    pub(super) fn queue_command(&mut self, intent: MediaPreview, now: Instant) {
        self.expire_commands(now);
        if let Err(message) = self.commands.push(intent, now) {
            self.command_error(self.commands.contact, message);
        }
    }

    fn next_command(&mut self, now: Instant) -> Option<Job> {
        self.poll(now);
        if !self.view.live || self.view.layout.is_none() {
            return None;
        }
        self.expire_commands(now);
        self.commands.jobs.front().copied()
    }

    fn allowed(&mut self, job: Job, target: Option<Destination>, now: Instant) -> bool {
        // A slow player query may have outlived a focus change and a new swipe.
        if self.next_command(now).map(|next| next.id) != Some(job.id) {
            return false;
        }
        self.foreground(target);
        target == Some(job.target)
    }

    #[cfg(test)]
    pub(crate) fn deliver_for_test(
        &mut self,
        target: Destination,
        now: Instant,
        result: Result<(), &'static str>,
    ) -> Option<Command> {
        let job = self.next_command(now)?;
        assert!(self.allowed(job, Some(target), now));
        self.finish_command(job, result);
        Some(job.command)
    }

    fn finish_command(&mut self, job: Job, result: Result<(), &'static str>) {
        // A cancellation can discard the job after Windows accepted the write.
        if result.is_ok() && job.command == Command::Mute && self.view.live {
            self.levels.written(Action::Volume);
            self.refresh_levels();
        }
        if !self.commands.jobs.front().is_some_and(|next| next.id == job.id) {
            return;
        }
        self.commands.jobs.pop_front();
        if let Err(message) = result {
            self.commands.jobs.retain(|next| next.contact != job.contact);
            self.command_error(job.contact, message);
            return;
        }
        if self.commands.error_contact.is_some_and(|failed| failed < job.contact) {
            self.view.command_error = None;
            self.commands.error_contact = None;
        }
    }
}

// Keep slow player calls off both the HID thread and the level worker.
pub(super) fn start(shared: &Shared) {
    let (wake, ready) = mpsc::sync_channel(1);
    shared.lock().unwrap().commands.wake = Some(wake);
    let weak = std::sync::Arc::downgrade(shared);
    std::thread::spawn(move || {
        let mut output = commands::Output::new();
        while ready.recv().is_ok() {
            while let Some(state) = weak.upgrade() {
                let job = state.lock().unwrap().next_command(Instant::now());
                let Some(job) = job else { break };
                let result = output.send(job.command, job.target, || {
                    let mut guard = state.lock().unwrap();
                    guard.allowed(job, commands::foreground(), Instant::now()).then_some(guard)
                });
                state.lock().unwrap().finish_command(job, result);
                std::thread::sleep(Duration::from_millis(60));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture::{
        zones::{Binding, Media, Shortcut, Zones},
        Frame, Settings, Touch,
    };

    const APP: Destination = Destination { window: 11, process: 22, generation: 1 };
    const CHORD: Shortcut = Shortcut { ctrl: true, alt: false, shift: true, key: b'K' };

    fn settings() -> Settings {
        Settings {
            zones: Zones {
                top: Binding::Media(Media::Tracks),
                bottom: Binding::Shortcut { shortcut: CHORD },
                corners: true,
                ..Zones::default()
            },
            ..Settings::default()
        }
    }

    fn live() -> Runtime {
        let mut state = Runtime::default();
        state.configure(settings(), true);
        state.foreground(Some(APP));
        state
    }

    fn at(start: Instant, ms: u32) -> Instant {
        start + Duration::from_millis(u64::from(ms))
    }

    fn report(state: &mut Runtime, start: Instant, ms: u32, point: Option<(f32, f32)>) {
        let touches = point.into_iter().map(|(x, y)| Touch { id: 1, x, y }).collect();
        let frame = Frame { touches, blocked: false };
        assert!(!state.receive_report(Some(frame), 0, ms, at(start, ms)));
    }

    fn drain(state: &mut Runtime, now: Instant) -> Vec<Command> {
        let mut heard = vec![];
        while let Some(command) = state.deliver_for_test(APP, now, Ok(())) {
            heard.push(command);
        }
        heard
    }

    #[test]
    fn live_play_pause_needs_a_full_swipe_or_clean_tap_and_never_repeats_before_lift() {
        let start = Instant::now();
        for y in [0.05, 0.95] {
            let mut state = Runtime::default();
            let play = Binding::Media(Media::PlayPause);
            let zones = Zones { top: play, bottom: play, corners: true, ..Zones::default() };
            state.configure(Settings { zones, ..Settings::default() }, true);
            state.foreground(Some(APP));
            let point = |x| Some((x, y));
            report(&mut state, start, 0, point(0.35));
            report(&mut state, start, 10, point(0.509));
            assert!(drain(&mut state, at(start, 11)).is_empty());
            report(&mut state, start, 20, point(0.51));
            assert_eq!(drain(&mut state, at(start, 21)), [Command::PlayPause]);
            report(&mut state, start, 30, point(0.80));
            report(&mut state, start, 40, point(0.16));
            report(&mut state, start, 50, None);
            assert!(drain(&mut state, at(start, 51)).is_empty());

            report(&mut state, start, 60, point(0.05));
            let click = Frame { touches: vec![Touch { id: 1, x: 0.05, y }], blocked: true };
            state.receive_report(Some(click), 0, 70, at(start, 70));
            report(&mut state, start, 80, None);
            assert!(drain(&mut state, at(start, 81)).is_empty());
            report(&mut state, start, 90, point(0.05));
            report(&mut state, start, 150, None);
            assert_eq!(drain(&mut state, at(start, 151)), [Command::PlayPause]);
        }
    }

    #[test]
    fn recipient_gets_only_new_steps_in_order_and_one_command_per_tap_or_shortcut() {
        let mut state = live();
        let start = Instant::now();
        for (ms, x) in [(0, 0.30), (10, 0.62), (20, 0.62), (30, 0.46)] {
            report(&mut state, start, ms, Some((x, 0.05)));
        }
        report(&mut state, start, 40, None);
        report(&mut state, start, 50, Some((0.03, 0.05)));
        report(&mut state, start, 100, None);
        report(&mut state, start, 110, None);
        for (ms, x) in [(120, 0.30), (130, 0.65), (140, 0.10)] {
            report(&mut state, start, ms, Some((x, 0.95)));
        }
        report(&mut state, start, 150, None);
        assert_eq!(
            drain(&mut state, at(start, 160)),
            [Command::Next, Command::Next, Command::Previous, Command::PlayPause, Command::Shortcut(CHORD),]
        );
    }

    #[test]
    fn a_second_pad_reusing_the_contact_id_cannot_finish_or_replay_a_shortcut() {
        let mut state = live();
        let start = Instant::now();
        let sample = |x| Frame { touches: vec![Touch { id: 1, x, y: 0.95 }], blocked: false };
        for (ms, x) in [(0, 0.30), (10, 0.50)] {
            assert!(!state.receive_touchpad(1, Some(sample(x)), 0, ms, ms, at(start, ms)));
        }
        let first = state.next_command(at(start, 10)).unwrap();
        assert_eq!(first.command, Command::Shortcut(CHORD));
        for (ms, x) in [(20, 0.51), (30, 0.90)] {
            assert!(!state.receive_touchpad(2, Some(sample(x)), 0, ms, ms, at(start, ms)));
        }
        assert!(!state.allowed(first, Some(APP), at(start, 31)));
        assert!(drain(&mut state, at(start, 32)).is_empty());

        // The second pad cannot supply the original contact's lift.
        assert!(!state.receive_touchpad(2, Some(Frame::default()), 0, 40, 40, at(start, 40)));
        assert!(!state.receive_touchpad(1, Some(Frame::default()), 0, 45, 45, at(start, 45)));
        for (ms, x) in [(50, 0.30), (60, 0.50)] {
            assert!(!state.receive_touchpad(2, Some(sample(x)), 0, ms, ms, at(start, ms)));
        }
        assert_eq!(drain(&mut state, at(start, 61)), [Command::Shortcut(CHORD)]);
    }

    #[test]
    fn invalid_coordinates_cancel_queued_steps_until_a_clean_lift() {
        let start = Instant::now();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.001, 1.001] {
            for point in [(bad, 0.05), (0.62, bad)] {
                let mut state = live();
                report(&mut state, start, 0, Some((0.30, 0.05)));
                report(&mut state, start, 10, Some((0.62, 0.05)));
                assert_eq!(state.commands.jobs.len(), 2);
                report(&mut state, start, 20, Some(point));
                assert!(state.view.touches.is_empty());
                assert!(state.view.layout.as_ref().unwrap().media.is_none());
                report(&mut state, start, 30, Some((0.30, 0.05)));
                report(&mut state, start, 40, Some((0.62, 0.05)));
                assert!(drain(&mut state, at(start, 41)).is_empty(), "{point:?}");
                report(&mut state, start, 50, None);
                report(&mut state, start, 60, Some((0.30, 0.05)));
                report(&mut state, start, 70, Some((0.62, 0.05)));
                assert_eq!(drain(&mut state, at(start, 71)), [Command::Next; 2]);
            }
        }
    }

    #[test]
    fn hold_waits_for_clean_lift_and_click_cancels_it() {
        let start = Instant::now();
        for (blocked, lift) in [(true, 550), (false, 520), (false, 550)] {
            let mut state = live();
            for ms in [0, 200, 400] {
                report(&mut state, start, ms, Some((0.03, 0.05)));
            }
            state.input_tick(at(start, 500), 500);
            assert_eq!(state.view.layout.as_ref().unwrap().media.unwrap().command, Command::Mute);
            assert!(drain(&mut state, at(start, 501)).is_empty());
            state.receive_report(Some(Frame { blocked, ..Frame::default() }), 0, lift, at(start, lift));
            report(&mut state, start, 560, None);
            let heard = drain(&mut state, at(start, 561));
            if blocked {
                assert!(heard.is_empty());
            } else {
                assert_eq!(heard, [Command::Mute]);
            }
        }
    }

    #[test]
    fn escape_after_clean_lift_invalidates_a_corner_already_taken_by_the_worker() {
        let start = Instant::now();
        let mut state = live();
        report(&mut state, start, 0, Some((0.03, 0.05)));
        report(&mut state, start, 100, None);
        let job = state.next_command(at(start, 105)).unwrap();
        assert_eq!(job.command, Command::PlayPause);
        assert!(matches!(state.gesture, Gesture::Idle));
        // Raw keyboard input forwards key-down only. Releasing Esc cannot rearm the job.
        state.key(true, 110);
        assert!(!state.allowed(job, Some(APP), at(start, 180)));
        assert!(drain(&mut state, at(start, 200)).is_empty());
    }

    #[test]
    fn a_new_split_or_blocked_contact_cannot_cancel_a_completed_corner_tap() {
        let start = Instant::now();
        for frame in [None, Some(Frame { blocked: true, ..Frame::default() })] {
            let mut state = live();
            report(&mut state, start, 0, Some((0.03, 0.05)));
            report(&mut state, start, 100, None);
            let job = state.next_command(at(start, 101)).unwrap();
            state.receive_report(frame, 0, 110, at(start, 110));
            assert!(state.allowed(job, Some(APP), at(start, 120)));
            assert_eq!(drain(&mut state, at(start, 121)), [Command::PlayPause]);
        }
    }

    #[test]
    fn preview_is_required_for_new_bindings_and_never_queues_commands() {
        let mut state = Runtime::default();
        let start = Instant::now();
        assert!(!state.view.can_save_zones(settings().zones));
        state.preview_settings(Some(settings())).unwrap();
        assert!(state.view.can_save_zones(settings().zones));
        for (y, expected) in [(0.05, Command::Next), (0.95, Command::Shortcut(CHORD))] {
            report(&mut state, start, 0, Some((0.30, y)));
            report(&mut state, start, 10, Some((0.50, y)));
            report(&mut state, start, 20, None);
            assert_eq!(
                state.view.layout.as_ref().unwrap().media,
                Some(MediaPreview { command: expected, count: 1 })
            );
            assert!(state.commands.jobs.is_empty());
            assert!(state.view.command_error.is_none());
        }
        state.configure(Settings::default(), true);
        assert!(!state.view.can_save_zones(settings().zones));
    }

    #[test]
    fn recheck_focus_pause_escape_and_age_after_delayed_player_query() {
        let start = Instant::now();
        for reason in ["focus", "pause", "escape", "timeout", "second finger"] {
            let mut state = live();
            report(&mut state, start, 0, Some((0.30, 0.05)));
            report(&mut state, start, 10, Some((0.62, 0.05)));
            let job = state.next_command(at(start, 10)).unwrap();
            let mut app = APP;
            let mut now = at(start, 20);
            match reason {
                "focus" => app.window += 1,
                "pause" => state.configure(settings(), false),
                "escape" => state.key(true, 20),
                "timeout" => {
                    report(&mut state, start, 15, None);
                    now = at(start, 510);
                }
                _ => {
                    state.receive_report(None, 0, 20, now);
                }
            }
            assert!(!state.allowed(job, Some(app), now), "{reason}");
            assert!(state.commands.jobs.is_empty(), "{reason}");
            if reason == "timeout" {
                assert_eq!(state.view.command_error, Some(EXPIRED));
            }
        }
    }

    #[test]
    fn background_swipe_cannot_transfer_to_a_new_window_or_resume_on_switch_back() {
        let start = Instant::now();
        let other = Destination { window: 12, ..APP };
        for target in [APP, other] {
            let mut state = live();
            report(&mut state, start, 0, Some((0.30, 0.95)));
            assert_eq!(state.commands.contact_target, Some(APP));
            // Gliscor was already in the background. No window blur callback.
            state.foreground(Some(other));
            state.foreground(Some(target));
            report(&mut state, start, 10, Some((0.62, 0.95)));
            report(&mut state, start, 20, None);
            assert!(state.commands.jobs.is_empty());
            report(&mut state, start, 30, Some((0.30, 0.95)));
            state.foreground(Some(target));
            report(&mut state, start, 40, Some((0.62, 0.95)));
            let now = at(start, 41);
            let job = state.next_command(now).unwrap();
            assert_eq!(job.target, target);
            assert!(state.allowed(job, Some(target), now));
            assert_eq!(job.command, Command::Shortcut(CHORD));
        }
    }

    #[test]
    fn a_switch_away_and_back_between_samples_invalidates_the_queued_shortcut() {
        let mut state = live();
        let start = Instant::now();
        report(&mut state, start, 0, Some((0.30, 0.95)));
        report(&mut state, start, 10, Some((0.62, 0.95)));
        report(&mut state, start, 20, None);
        let job = state.next_command(at(start, 21)).unwrap();
        assert_eq!(job.command, Command::Shortcut(CHORD));
        let returned = Destination { generation: APP.generation + 2, ..APP };
        assert!(!state.allowed(job, Some(returned), at(start, 22)));
        assert!(state.commands.jobs.is_empty());
    }

    #[test]
    fn enqueue_reports_expired_steps_even_when_the_new_step_succeeds() {
        let mut state = live();
        let start = Instant::now();
        report(&mut state, start, 0, Some((0.30, 0.05)));
        state.commands.input_delay = Duration::from_millis(490);
        report(&mut state, start, 10, Some((0.62, 0.05)));
        assert_eq!(state.commands.jobs.len(), 2);
        state.commands.input_delay = Duration::ZERO;
        report(&mut state, start, 20, Some((0.46, 0.05)));
        assert_eq!(state.view.command_error, Some(EXPIRED));
        assert_eq!(drain(&mut state, at(start, 21)), [Command::Previous]);
        assert_eq!(state.view.command_error, Some(EXPIRED));
    }

    #[test]
    fn success_on_an_already_queued_later_swipe_clears_a_delayed_failure() {
        let mut state = live();
        let start = Instant::now();
        for ms in [0, 30] {
            report(&mut state, start, ms, Some((0.30, 0.05)));
            report(&mut state, start, ms + 10, Some((0.50, 0.05)));
            report(&mut state, start, ms + 20, None);
        }
        let job = state.next_command(at(start, 51)).unwrap();
        state.finish_command(job, Err("player unavailable"));
        assert_eq!(state.view.command_error, Some("player unavailable"));
        assert_eq!(drain(&mut state, at(start, 52)), [Command::Next]);
        assert!(state.view.command_error.is_none());
    }

    #[test]
    fn expiry_is_attributed_to_the_swipe_that_queued_the_step() {
        let mut state = live();
        let start = Instant::now();
        for ms in [0, 30] {
            state.commands.input_delay = if ms == 0 { Duration::from_millis(450) } else { Duration::ZERO };
            report(&mut state, start, ms, Some((0.30, 0.05)));
            report(&mut state, start, ms + 10, Some((0.50, 0.05)));
            report(&mut state, start, ms + 20, None);
        }
        let second = state.next_command(at(start, 60)).unwrap();
        assert_eq!(state.view.command_error, Some(EXPIRED));
        state.finish_command(second, Ok(()));
        assert!(state.view.command_error.is_none());
    }

    #[test]
    fn completed_mute_after_escape_refreshes_live_audio_without_restoring_commands() {
        let mut state = live();
        let start = Instant::now();
        for ms in [0, 200, 400] {
            report(&mut state, start, ms, Some((0.03, 0.05)));
        }
        state.input_tick(at(start, 500), 500);
        report(&mut state, start, 520, None);
        let job = state.next_command(at(start, 521)).unwrap();
        assert_eq!(job.command, Command::Mute);
        state.key(true, 522);
        state.view.reading = false;
        state.finish_command(job, Ok(()));
        assert!(state.view.reading);
        assert!(state.commands.jobs.is_empty());
        assert!(state.view.command_error.is_none());
    }

    #[test]
    fn full_queue_rejects_a_whole_step_batch_without_reordering_prior_actions() {
        let mut state = live();
        state.commands.begin();
        let start = Instant::now();
        let next = MediaPreview { command: Command::Next, count: MAX_PENDING as u32 - 1 };
        state.commands.push(next, start).unwrap();
        let back = MediaPreview { command: Command::Previous, count: 2 };
        assert!(state.commands.push(back, start).is_err());
        assert!(state.commands.push(MediaPreview { count: 0, ..next }, start).is_err());
        assert_eq!(drain(&mut state, start), vec![Command::Next; MAX_PENDING - 1]);
    }

    #[test]
    fn windows_message_delay_counts_toward_the_deadline_without_dropping_fresh_steps() {
        let mut state = live();
        let start = Instant::now();
        report(&mut state, start, 0, Some((0.30, 0.05)));
        state.commands.input_delay = Duration::from_millis(450);
        report(&mut state, start, 10, Some((0.62, 0.05)));
        state.commands.input_delay = Duration::ZERO;
        report(&mut state, start, 20, Some((0.46, 0.05)));
        report(&mut state, start, 30, None);
        assert_eq!(state.commands.jobs.len(), 3);
        assert_eq!(drain(&mut state, at(start, 60)), [Command::Previous]);
        assert_eq!(state.view.command_error, Some(EXPIRED));
    }

    #[test]
    fn late_completion_cannot_cancel_a_new_windows_shortcut() {
        let mut state = live();
        let start = Instant::now();
        report(&mut state, start, 0, Some((0.30, 0.05)));
        report(&mut state, start, 10, Some((0.62, 0.05)));
        let stale = state.next_command(at(start, 11)).unwrap();
        let new = Destination { process: 33, ..APP };
        state.foreground(Some(new));
        report(&mut state, start, 20, None);
        report(&mut state, start, 30, Some((0.30, 0.95)));
        report(&mut state, start, 40, Some((0.62, 0.95)));
        let now = at(start, 41);
        assert!(!state.allowed(stale, Some(APP), now));
        state.finish_command(stale, Err("late"));
        let job = state.next_command(now).unwrap();
        assert!(state.allowed(job, Some(new), now));
        assert_eq!(job.command, Command::Shortcut(CHORD));
        assert!(state.view.command_error.is_none());
    }

    #[test]
    fn absent_window_and_unsupported_player_do_not_replay_the_rest_of_a_swipe() {
        let start = Instant::now();
        let mut state = live();
        state.foreground(None);
        report(&mut state, start, 0, Some((0.30, 0.05)));
        report(&mut state, start, 10, Some((0.62, 0.05)));
        assert!(state.view.command_error.is_some());
        assert!(state.commands.jobs.is_empty());
        report(&mut state, start, 20, None);
        state.foreground(Some(APP));
        report(&mut state, start, 30, Some((0.30, 0.05)));
        report(&mut state, start, 40, Some((0.62, 0.05)));
        let job = state.next_command(at(start, 41)).unwrap();
        state.finish_command(job, Err("unsupported"));
        assert_eq!(state.view.command_error, Some("unsupported"));
        assert!(drain(&mut state, at(start, 42)).is_empty());
    }
}
