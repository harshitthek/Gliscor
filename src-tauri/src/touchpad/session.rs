//! Keep the reader tied to the active login. No dependency on a particular init system.
use super::{Error, Result};
use nix::libc;
use std::fs;
use std::time::{Duration, Instant};

enum Seat {
    Login(String),
    Console(String),
}

impl Seat {
    fn current() -> Result<Self> {
        if let Ok(id) = std::env::var("XDG_SESSION_ID") {
            if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                for manager in ["systemd", "elogind"] {
                    let path = format!("/run/{manager}/sessions/{id}");
                    if fs::metadata(&path).is_ok() {
                        return Ok(Self::Login(path));
                    }
                }
            }
        }
        let number = std::env::var("XDG_VTNR").ok().and_then(|s| s.parse::<u32>().ok());
        match number {
            Some(n) if n > 0 => Ok(Self::Console(format!("tty{n}"))),
            _ => Err(Error::Session),
        }
    }

    fn active(&self) -> bool {
        match self {
            Self::Login(path) => {
                fs::read_to_string(path).is_ok_and(|data| data.lines().any(|line| line == "ACTIVE=1"))
            }
            Self::Console(tty) => {
                fs::read_to_string("/sys/class/tty/tty0/active").is_ok_and(|active| active.trim() == tty)
            }
        }
    }
}

fn boot_time() -> Result<Duration> {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: The kernel writes a single timespec. BOOTTIME advances during suspend.
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time) } != 0 {
        return Err(Error::Session);
    }
    Ok(Duration::new(time.tv_sec as u64, time.tv_nsec as u32))
}

pub(super) struct Session {
    seat: Seat,
    start: Instant,
    boot: Duration,
    last: Duration,
}

fn uninterrupted(elapsed: Duration, boot: Duration, last: Duration) -> bool {
    elapsed.saturating_sub(last) < Duration::from_secs(1)
        && boot.saturating_sub(elapsed) < Duration::from_millis(20)
}

impl Session {
    pub(super) fn new() -> Result<Self> {
        let seat = Seat::current()?;
        if !seat.active() {
            return Err(Error::Session);
        }
        Ok(Self { seat, start: Instant::now(), boot: boot_time()?, last: Duration::ZERO })
    }

    pub(super) fn now(&mut self) -> Result<u32> {
        let elapsed = self.start.elapsed();
        let boot = boot_time()?.saturating_sub(self.boot);
        if !uninterrupted(elapsed, boot, self.last) || !self.seat.active() {
            return Err(Error::Session);
        }
        self.last = elapsed;
        Ok(elapsed.as_millis() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalled_reader_or_sleep_requires_reselection() {
        let ms = Duration::from_millis;
        assert!(uninterrupted(ms(1200), ms(1201), ms(1180)));
        assert!(!uninterrupted(ms(1200), ms(1200), ms(200)));
        assert!(!uninterrupted(ms(1200), ms(1220), ms(1180)));
    }
}
