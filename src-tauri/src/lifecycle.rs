use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::System::SystemInformation::GetTickCount64;

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Suspend,
    Resume,
    Lock,
    Unlock,
    Disconnect,
    Connect,
    Display,
    Audio,
    Device,
}

// One atomic snapshot lets a COM callback invalidate a slow output without
// waiting on either the input or output thread. Independent flags handle a
// lock followed by sleep, then a resume while the session is still locked.
#[derive(Default)]
pub struct Signals {
    epoch: AtomicU64,
    cutoff: AtomicU64,
}

impl Signals {
    pub fn notify(&self, event: Event) {
        self.cutoff.fetch_max(unsafe { GetTickCount64() }, Ordering::Release);
        // AtomicU64::update requires Rust 1.95. Recompute from the winning
        // value on contention so simultaneous events keep each other's flags.
        let mut old = self.epoch.load(Ordering::Acquire);
        loop {
            let next = old.wrapping_add(8);
            let new = match event {
                Event::Suspend => next | 1,
                Event::Resume => next & !1,
                Event::Lock => next | 2,
                Event::Unlock => next & !2,
                Event::Disconnect => next | 4,
                Event::Connect => next & !4,
                Event::Display | Event::Audio | Event::Device => next,
            };
            match self.epoch.compare_exchange_weak(old, new, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break,
                Err(observed) => old = observed,
            }
        }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    // MSG.time has only the low 32 bits of system uptime. Compare ages so
    // a queued lift from before a transition cannot rearm the next swipe.
    pub fn fresh(&self, time: u32) -> bool {
        let cutoff = self.cutoff.load(Ordering::Acquire);
        Self::after(time, cutoff, unsafe { GetTickCount64() })
    }

    fn after(time: u32, cutoff: u64, now: u64) -> bool {
        cutoff == 0 || u64::from((now as u32).wrapping_sub(time)) < now.saturating_sub(cutoff)
    }

    pub fn paused(epoch: u64) -> bool {
        epoch & 7 != 0
    }
}

#[test]
fn queued_input_must_postdate_the_last_event_even_across_tick_wrap() {
    let wrap = u64::from(u32::MAX) + 1;
    assert!(Signals::after(0, 0, 10));
    assert!(!Signals::after(99, 100, 150));
    assert!(!Signals::after(100, 100, 150));
    assert!(Signals::after(101, 100, 150));
    assert!(!Signals::after(u32::MAX, wrap + 1, wrap + 5));
    assert!(Signals::after(1, wrap - 1, wrap + 5));
}

#[test]
fn concurrent_notifications_preserve_all_pauses_and_count_each_event() {
    let signals = Signals::default();
    let start = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for event in [Event::Suspend, Event::Lock, Event::Disconnect, Event::Audio] {
            let (signals, start) = (&signals, &start);
            scope.spawn(move || {
                start.wait();
                for _ in 0..100 {
                    signals.notify(event);
                }
            });
        }
    });
    assert_eq!(signals.epoch(), 400 * 8 + 7);
    for (event, flags) in [(Event::Unlock, 5), (Event::Resume, 4), (Event::Connect, 0)] {
        signals.notify(event);
        assert_eq!(signals.epoch() & 7, flags);
        assert_eq!(Signals::paused(signals.epoch()), flags != 0);
    }
}

#[test]
fn wrapping_the_epoch_keeps_an_independent_session_lock() {
    let signals = Signals::default();
    // Last generation with Suspend and Lock set, Disconnect clear.
    signals.epoch.store(u64::MAX - 4, Ordering::Relaxed);
    signals.notify(Event::Resume);
    assert_eq!(signals.epoch(), 2);
    signals.notify(Event::Unlock);
    assert_eq!(signals.epoch(), 8);
}
