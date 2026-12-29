use super::{Action, Runtime, Shared, Signals};
use crate::output::probe::Probe;
use std::sync::{
    mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender},
    Arc,
};
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const PANEL_SETTLE: Duration = Duration::from_millis(120);

#[derive(Clone, Copy, Default)]
struct Sample {
    request: u64,
    volume: u64,
    brightness: u64,
}

#[derive(Default)]
pub(super) struct Monitor {
    wake: Option<SyncSender<()>>,
    sample: Sample,
    retry_volume: bool,
    retry_brightness: bool,
    settle_until: Option<Instant>,
}

impl Monitor {
    pub fn defer_brightness(&mut self, now: Instant) {
        self.retry_brightness = false;
        self.settle_until = Some(now + PANEL_SETTLE);
    }

    pub fn written(&mut self, action: Action) {
        let version = match action {
            Action::Brightness => {
                self.settle_until = None;
                &mut self.sample.brightness
            }
            Action::Volume => &mut self.sample.volume,
            Action::Off => return,
        };
        *version = version.wrapping_add(1);
    }
}

impl Runtime {
    fn level_sources(&self) -> (bool, bool) {
        use crate::gesture::zones::{Binding, Media};
        let settings = self.view.settings;
        let z = settings.zones;
        let actions = [settings.left.action, settings.right.action, z.lower_left, z.lower_right];
        let strips = [z.top, z.bottom];
        let audio = actions.contains(&Action::Volume)
            || strips.contains(&Binding::Level(Action::Volume))
            || strips.contains(&Binding::Media(Media::Mute))
            || self.view.layout.as_ref().is_some_and(|map| map.active_corners());
        let panel =
            actions.contains(&Action::Brightness) || strips.contains(&Binding::Level(Action::Brightness));
        (audio, panel)
    }

    fn can_read_levels(&self) -> bool {
        self.view.live && self.epoch == self.signals.epoch() && !Signals::paused(self.epoch)
    }

    pub fn refresh_levels(&mut self) {
        self.levels.retry_volume = false;
        self.levels.retry_brightness = false;
        self.levels.sample.request = self.levels.sample.request.wrapping_add(1);
        self.view.reading = self.can_read_levels();
        if !self.view.reading {
            self.levels.settle_until = None;
        }
        if let Some(wake) = &self.levels.wake {
            let _ = wake.try_send(());
        }
    }

    // The input timer also runs after cancellation, a timeout, or the
    // last write. Coalesce any suppressed samples into one fresh check.
    pub(super) fn retry_idle_levels(&mut self, now: Instant) {
        // A slow panel can emit its change event before its new reading is
        // available. Schedule one measurement after the final write instead
        // of sleeping on the action worker or repeating the write.
        if self.levels.settle_until.is_some_and(|deadline| now >= deadline)
            && !self.delivery.busy(Action::Brightness)
        {
            self.levels.settle_until = None;
            self.refresh_levels();
            return;
        }
        if (self.levels.retry_volume && !self.delivery.busy(Action::Volume))
            || (self.levels.retry_brightness && !self.delivery.busy(Action::Brightness))
        {
            self.refresh_levels();
        }
    }

    #[cfg(test)]
    pub(crate) fn sample_for_test(&mut self, volume: Option<(i32, bool)>, brightness: Option<i32>) {
        self.accept_levels(self.levels.sample, volume, brightness);
    }

    fn accept_levels(&mut self, sample: Sample, volume: Option<(i32, bool)>, brightness: Option<i32>) {
        let current = self.levels.sample;
        if !self.can_read_levels() || sample.request != current.request {
            return;
        }
        self.view.reading = false;
        // A newer write supersedes this sample. If a swipe is still pending,
        // read again once it completes or is cancelled.
        if current.volume == sample.volume {
            self.levels.retry_volume = self.delivery.busy(Action::Volume);
            if !self.levels.retry_volume {
                let valid = volume.filter(|(level, _)| (0..=100).contains(level));
                self.view.volume = valid.map(|(level, _)| level);
                self.view.muted = valid.is_some_and(|(_, muted)| muted);
            }
        }
        self.accept_brightness(sample, brightness);
    }

    // A panel event contains no audio observation. A missing panel reading
    // is a failed measurement, not an instruction to keep the previous value.
    fn accept_brightness(&mut self, sample: Sample, brightness: Option<i32>) {
        let current = self.levels.sample;
        if !self.can_read_levels()
            || sample.request != current.request
            || sample.brightness != current.brightness
            || self.levels.settle_until.is_some()
        {
            return;
        }
        self.levels.retry_brightness = self.delivery.busy(Action::Brightness);
        if !self.levels.retry_brightness {
            self.view.brightness = brightness.filter(|level| (0..=100).contains(level));
            if let Some((_, indicator)) = &mut self.indicator {
                indicator.resolve_brightness(self.view.brightness);
            }
        }
    }
}

// Both a missing subscription and a subscription that later ends return
// None. Sleep on the refresh channel so Preview and device changes interrupt
// fallback polling immediately. A healthy subscription supplies its own wait.
fn panel_due(event: Option<bool>, requests: &Receiver<()>, interval: Duration) -> bool {
    event.unwrap_or_else(|| matches!(requests.recv_timeout(interval), Err(RecvTimeoutError::Timeout)))
}

pub(super) fn start(shared: &Shared) {
    let (wake, requests) = sync_channel(1);
    {
        let mut state = shared.lock().unwrap();
        state.levels.wake = Some(wake);
        state.refresh_levels();
    }
    let weak = Arc::downgrade(shared);
    std::thread::spawn(move || {
        if requests.recv().is_err() {
            return;
        }
        let mut reader = Probe::default();
        let mut session = None;
        'request: loop {
            let Some(shared) = weak.upgrade() else { return };
            let setup = {
                let state = shared.lock().unwrap();
                // The generation under this lock includes every queued wake.
                let _ = requests.try_recv();
                state.can_read_levels().then(|| (state.levels.sample, state.level_sources()))
            };
            let Some((sample, (audio, panel))) = setup else {
                reader = Probe::default();
                drop(shared);
                if requests.recv().is_err() {
                    return;
                }
                continue;
            };
            if session != Some(sample.request) {
                reader = Probe::default();
                session = Some(sample.request);
            }
            let volume = if audio { reader.volume() } else { None };
            if shared.lock().unwrap().levels.sample.request != sample.request {
                continue;
            }
            let brightness = if panel { reader.brightness() } else { None };
            shared.lock().unwrap().accept_levels(sample, volume, brightness);
            drop(shared);
            if (audio && volume.is_none()) || (panel && brightness.is_none()) {
                // Reuse the helper on unsupported hardware. A timeout has
                // already discarded the stalled process inside Probe.
                if requests.recv_timeout(POLL_INTERVAL) == Err(RecvTimeoutError::Disconnected) {
                    return;
                }
                continue;
            }
            if !panel {
                reader = Probe::default();
                if requests.recv().is_err() {
                    return;
                }
                continue;
            }
            loop {
                let due = panel_due(reader.changed(), &requests, POLL_INTERVAL);
                let Some(shared) = weak.upgrade() else { return };
                let stamp = {
                    let state = shared.lock().unwrap();
                    if !state.can_read_levels() || state.levels.sample.request != sample.request {
                        continue 'request;
                    }
                    state.levels.sample
                };
                if due {
                    let level = reader.brightness();
                    shared.lock().unwrap().accept_brightness(stamp, level);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gesture::Settings, input::hud::Indicator, lifecycle::Event, output::Outcome};

    #[test]
    fn only_reachable_mute_actions_need_audio_when_no_strip_controls_volume() {
        use crate::gesture::zones::{Binding, Media};
        let mut state = Runtime::default();
        let mut settings = Settings::default();
        settings.left.action = Action::Off;
        settings.right.action = Action::Off;
        settings.zones.corners = true;
        settings.zones.top = Binding::Media(Media::PlayPause);
        state.configure(settings, true);
        assert_eq!(state.level_sources(), (false, false));

        settings.zones.lower_left = Action::Brightness;
        state.configure(settings, true);
        assert_eq!(state.level_sources(), (false, true));
        settings.zones.bottom = Binding::Media(Media::Tracks);
        state.configure(settings, true);
        assert_eq!(state.level_sources(), (true, true));
        settings.zones.corners = false;
        state.configure(settings, true);
        assert_eq!(state.level_sources(), (false, true));
        settings.zones.top = Binding::Media(Media::Mute);
        state.configure(settings, true);
        assert_eq!(state.level_sources(), (true, true));
    }

    fn delayed_panel(now: Instant) -> Runtime {
        let mut state = Runtime::default();
        state.configure(Settings::default(), true);
        state.sample_for_test(None, Some(71));
        assert!(state.delivery.push(Action::Brightness, -1, now));
        let ticket = state.delivery.next(now).unwrap();
        assert_eq!(state.target(ticket, 71, false, now), Some(70));
        state.delivery.end(false);
        state.complete(ticket, Outcome::Unverified, now);
        state
    }

    #[test]
    fn a_delayed_panel_settles_once_without_an_error_or_another_write() {
        let now = Instant::now();
        let mut state = delayed_panel(now);
        let early = state.levels.sample;
        state.accept_brightness(early, Some(71));
        state.poll(now + PANEL_SETTLE - Duration::from_millis(1));
        assert_eq!(state.view.brightness, Some(71));
        assert_eq!(state.indicator(now), Some(Indicator::pending(Action::Brightness, 70, false)));
        assert!(state.view.error.is_none() && !state.view.reading);
        state.poll(now + PANEL_SETTLE);
        state.poll(now + PANEL_SETTLE);
        assert_eq!(state.levels.sample.request, early.request + 1);
        assert!(state.view.reading && state.delivery.next(now + PANEL_SETTLE).is_none());
        state.accept_levels(early, None, Some(71));
        assert!(state.view.reading);
        state.accept_levels(state.levels.sample, None, Some(70));
        assert_eq!(state.view.brightness, Some(70));
        assert!(state.view.error.is_none());
        assert_eq!(state.indicator(now), Some(Indicator::confirmed(Action::Brightness, Some((70, false)))));
        assert!(state.indicator(now + Duration::from_millis(1200)).is_none());
    }

    #[test]
    fn the_latest_write_supersedes_pending_panel_confirmation() {
        let now = Instant::now();
        let mut state = delayed_panel(now);
        let sample = state.levels.sample;
        assert!(state.delivery.push(Action::Brightness, -5, now));
        let ticket = state.delivery.next(now).unwrap();
        assert_eq!(state.target(ticket, 70, false, now), Some(65));
        state.poll(now + PANEL_SETTLE);
        assert!(!state.view.reading);
        state.complete(ticket, Outcome::Level { value: 65, observed_mute: None }, now + PANEL_SETTLE);
        state.poll(now + PANEL_SETTLE);
        state.accept_levels(sample, None, Some(70));
        assert_eq!(state.levels.sample.request, sample.request);
        assert_eq!(state.view.brightness, Some(65));
        assert_eq!(
            state.indicator(now + PANEL_SETTLE),
            Some(Indicator::confirmed(Action::Brightness, Some((65, false))))
        );
    }

    #[test]
    fn a_missing_panel_after_settling_never_confirms_the_requested_value() {
        let now = Instant::now();
        let mut state = delayed_panel(now);
        state.poll(now + PANEL_SETTLE);
        state.accept_levels(state.levels.sample, None, None);
        assert_eq!(state.view.brightness, None);
        assert_eq!(state.indicator(now + PANEL_SETTLE), Some(Indicator::confirmed(Action::Brightness, None)));
        state.configure(Settings::default(), false);
        state.accept_brightness(state.levels.sample, Some(70));
        assert_eq!(state.view.brightness, Some(50));
        assert!(state.indicator(now + PANEL_SETTLE).is_none());
    }

    #[test]
    fn idle_levels_load_on_live_and_recover_after_a_display_change() {
        let mut state = Runtime::default();
        let (wake, requests) = sync_channel(1);
        state.levels.wake = Some(wake);
        state.configure(Settings::default(), true);
        assert!(requests.try_recv().is_ok() && state.view.reading);
        let sample = state.levels.sample;
        state.accept_levels(sample, Some((0, true)), Some(100));
        assert_eq!((state.view.volume, state.view.brightness), (Some(0), Some(100)));
        assert!(state.view.muted && !state.view.reading);
        assert!(state.indicator.is_none() && state.view.error.is_none());
        state.signals.notify(Event::Display);
        state.accept_levels(sample, None, Some(21));
        assert_eq!(state.view.brightness, Some(100));
        state.poll(std::time::Instant::now());
        assert!(requests.try_recv().is_ok());
        state.accept_levels(sample, None, Some(21));
        assert_eq!(state.view.brightness, None);
        state.accept_levels(state.levels.sample, None, Some(0));
        assert_eq!(state.view.brightness, Some(0));
    }

    #[test]
    fn a_cancelled_swipe_leaves_a_valid_idle_reading() {
        let mut state = Runtime::default();
        state.configure(Settings::default(), true);
        let now = std::time::Instant::now();
        let sample = state.levels.sample;
        state.accept_levels(sample, None, Some(42));
        assert_eq!(state.view.brightness, Some(42));
        assert!(state.delivery.push(Action::Brightness, 2, now));
        state.accept_levels(sample, None, Some(43));
        state.poll(now);
        assert_eq!(state.levels.sample.request, sample.request);
        assert_eq!(state.view.brightness, Some(42));
        state.delivery.end(true);
        state.poll(now);
        assert_ne!(state.levels.sample.request, sample.request);
        assert!(state.view.reading);
        state.accept_levels(state.levels.sample, None, Some(43));
        assert_eq!(state.view.brightness, Some(43));
    }

    #[test]
    fn a_late_write_refreshes_idle_levels_without_restoring_the_popup() {
        let now = std::time::Instant::now();
        for outcome in [
            crate::output::Outcome::Level { value: 52, observed_mute: None },
            crate::output::Outcome::Unverified,
            crate::output::Outcome::Failed,
            crate::output::Outcome::Skipped,
        ] {
            let mut state = Runtime::default();
            state.configure(Settings::default(), true);
            let sample = state.levels.sample;
            state.accept_levels(sample, None, Some(50));
            assert!(state.delivery.push(Action::Brightness, 2, now));
            let ticket = state.delivery.next(now).unwrap();
            assert_eq!(state.target(ticket, 50, false, now), Some(52));
            state.cancel(true);
            state.complete(ticket, outcome, now);
            assert!(state.indicator(now).is_none() && state.view.error.is_none());
            if outcome == crate::output::Outcome::Skipped {
                assert_eq!(sample.request, state.levels.sample.request);
                continue;
            }
            assert!(state.view.reading);
            state.accept_levels(sample, None, Some(48));
            assert_eq!(state.view.brightness, Some(50));
            state.accept_levels(state.levels.sample, None, Some(52));
            assert_eq!(state.view.brightness, Some(52));
        }
    }

    #[test]
    fn suppressed_volume_is_rechecked_once_after_the_last_write() {
        let mut state = Runtime::default();
        state.configure(Settings::default(), true);
        let now = std::time::Instant::now();
        let sample = state.levels.sample;
        assert!(state.delivery.push(Action::Volume, 2, now));
        state.accept_levels(sample, Some((21, true)), Some(70));
        assert_eq!((state.view.volume, state.view.brightness), (None, Some(70)));
        let ticket = state.delivery.next(now).unwrap();
        assert_eq!(state.target(ticket, 21, true, now), Some(23));
        state.complete(ticket, crate::output::Outcome::Level { value: 23, observed_mute: Some(true) }, now);
        state.poll(now);
        state.poll(now);
        assert_eq!(state.levels.sample.request, sample.request + 1);
        state.accept_levels(sample, Some((21, true)), None);
        assert_eq!(state.view.volume, Some(23));
        state.accept_levels(state.levels.sample, Some((25, false)), None);
        assert_eq!(state.view.volume, Some(25));
        assert!(!state.view.muted);
    }

    #[test]
    fn event_loss_polls_again_and_a_refresh_interrupts_the_wait() {
        let (wake, requests) = sync_channel(1);
        let now = Duration::ZERO;
        assert!(!panel_due(Some(false), &requests, now));
        assert!(panel_due(Some(true), &requests, now));
        assert!(panel_due(None, &requests, now));
        assert!(panel_due(None, &requests, now));
        wake.send(()).unwrap();
        assert!(!panel_due(None, &requests, now));
        drop(wake);
        assert!(!panel_due(None, &requests, now));
    }

    #[test]
    fn missing_and_invalid_results_clear_only_the_sampled_levels() {
        let mut state = Runtime::default();
        state.configure(Settings::default(), true);
        let sample = state.levels.sample;
        for invalid in [None, Some(-1), Some(101)] {
            state.accept_levels(sample, Some((33, true)), Some(67));
            state.accept_brightness(sample, invalid);
            assert_eq!((state.view.volume, state.view.brightness), (Some(33), None));
            assert!(state.view.muted);
            state.accept_levels(sample, invalid.map(|v| (v, true)), Some(0));
            assert_eq!((state.view.volume, state.view.brightness), (None, Some(0)));
            assert!(!state.view.muted);
            state.accept_levels(sample, Some((0, false)), invalid);
            assert_eq!((state.view.volume, state.view.brightness), (Some(0), None));
        }
    }

    #[test]
    fn failed_busy_reads_retry_once_after_cancellation() {
        for action in [Action::Volume, Action::Brightness] {
            let mut state = Runtime::default();
            let (wake, requests) = sync_channel(1);
            state.levels.wake = Some(wake);
            state.configure(Settings::default(), true);
            requests.try_recv().unwrap();
            let sample = state.levels.sample;
            state.accept_levels(sample, Some((33, true)), Some(67));
            let now = std::time::Instant::now();
            assert!(state.delivery.push(action, 2, now));
            state.accept_levels(sample, None, None);
            state.poll(now);
            assert!(requests.try_recv().is_err());
            assert!(state.view.level(action).is_some());
            state.delivery.end(true);
            state.poll(now);
            requests.try_recv().unwrap();
            state.accept_levels(state.levels.sample, None, None);
            state.poll(now);
            assert!(requests.try_recv().is_err());
            assert_eq!((state.view.volume, state.view.brightness), (None, None));
            assert!(!state.view.reading && !state.view.muted);
        }
    }

    #[test]
    fn idle_reads_never_overwrite_preview_or_a_more_recent_swipe() {
        let mut state = Runtime::default();
        state.configure(Settings::default(), true);
        let first = state.levels.sample;
        state.levels.written(Action::Brightness);
        state.view.brightness = Some(67);
        state.accept_levels(first, Some((34, false)), Some(80));
        assert_eq!((state.view.volume, state.view.brightness), (Some(34), Some(67)));
        for invalid in [None, Some(-1), Some(101)] {
            state.accept_brightness(first, invalid);
            assert_eq!(state.view.brightness, Some(67));
        }
        state.configure(Settings::default(), false);
        state.accept_levels(first, Some((91, true)), Some(99));
        assert_eq!((state.view.volume, state.view.brightness), (Some(50), Some(50)));
        assert!(!state.view.reading && !state.view.muted);
    }
}
