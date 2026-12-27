//! Keep the reader tied to the active login. No dependency on a particular init system.
use super::{Error, Result};
use nix::libc;
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nix::sys::inotify::{AddWatchFlags, InitFlags, Inotify};
use std::fs::{self, File};
use std::io::Read;
use std::os::fd::AsFd;
use std::path::Path;
use std::time::{Duration, Instant};

enum Seat {
    Login(Inotify),
    Console(File),
}

impl Seat {
    fn current() -> Result<Self> {
        if let Ok(id) = std::env::var("XDG_SESSION_ID") {
            if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                for manager in ["systemd", "elogind"] {
                    let path = format!("/run/{manager}/sessions/{id}");
                    if fs::metadata(&path).is_ok() {
                        return Self::login(Path::new(&path));
                    }
                }
            }
        }
        let number = std::env::var("XDG_VTNR").ok().and_then(|s| s.parse::<u32>().ok());
        match number {
            Some(n) if n > 0 => {
                let mut file = File::open("/sys/class/tty/tty0/active").map_err(|_| Error::Session)?;
                let mut active = String::new();
                file.read_to_string(&mut active).map_err(|_| Error::Session)?;
                if active.trim() != format!("tty{n}") {
                    return Err(Error::Session);
                }
                Ok(Self::Console(file))
            }
            _ => Err(Error::Session),
        }
    }

    fn login(path: &Path) -> Result<Self> {
        // Arm before checking ACTIVE. Even a switch away and back in one
        // polling interval must invalidate the selection.
        let flags = InitFlags::IN_NONBLOCK | InitFlags::IN_CLOEXEC;
        let watch = Inotify::init(flags).map_err(|_| Error::Session)?;
        let changes = AddWatchFlags::IN_ATTRIB
            | AddWatchFlags::IN_MODIFY
            | AddWatchFlags::IN_DELETE_SELF
            | AddWatchFlags::IN_MOVE_SELF;
        watch.add_watch(path, changes).map_err(|_| Error::Session)?;
        let state = fs::read_to_string(path).map_err(|_| Error::Session)?;
        if !state.lines().any(|line| line == "ACTIVE=1") {
            return Err(Error::Session);
        }
        Ok(Self::Login(watch))
    }

    fn unchanged(&self) -> bool {
        // Never drain notifications or reread the sysfs file. Its original
        // descriptor stays readable via POLLPRI after any terminal switch.
        let fd = match self {
            Self::Login(watch) => PollFd::new(watch.as_fd(), PollFlags::POLLIN),
            Self::Console(file) => PollFd::new(file.as_fd(), PollFlags::POLLPRI),
        };
        matches!(poll(&mut [fd], PollTimeout::ZERO), Ok(0))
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
        Self::start(Seat::current()?)
    }

    fn start(seat: Seat) -> Result<Self> {
        Ok(Self { seat, start: Instant::now(), boot: boot_time()?, last: Duration::ZERO })
    }

    fn now(&mut self) -> Result<u32> {
        let elapsed = self.start.elapsed();
        let boot = boot_time()?.saturating_sub(self.boot);
        if !uninterrupted(elapsed, boot, self.last) || !self.seat.unchanged() {
            return Err(Error::Session);
        }
        self.last = elapsed;
        Ok(elapsed.as_millis() as u32)
    }

    pub(super) fn guarded<T>(&mut self, read: impl FnOnce(u32) -> Result<T>) -> Result<T> {
        let value = read(self.now()?)?;
        // A switch during a read must also discard the result.
        self.now()?;
        Ok(value)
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

    #[test]
    fn switching_away_and_back_between_polls_invalidates_the_reader() {
        let path = std::env::temp_dir().join(format!("gliscor-login-{}", std::process::id()));
        File::create_new(&path).unwrap();
        fs::write(&path, "ACTIVE=0\n").unwrap();
        assert!(matches!(Seat::login(&path), Err(Error::Session)));
        fs::write(&path, "ACTIVE=1\n").unwrap();
        let mut session = Session::start(Seat::login(&path).unwrap()).unwrap();
        assert_eq!(session.guarded(|_| Ok(5)), Ok(5));
        fs::write(&path, "ACTIVE=0\n").unwrap();
        fs::write(&path, "ACTIVE=1\n").unwrap();
        assert_eq!(session.guarded::<()>(|_| panic!("stale reader ran")), Err(Error::Session));
        assert_eq!(session.guarded(|_| Ok(6)), Err(Error::Session));
        let mut fresh = Session::start(Seat::login(&path).unwrap()).unwrap();
        assert_eq!(fresh.guarded(|_| Ok(7)), Ok(7));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn replacing_the_active_login_during_a_read_discards_the_result() {
        let root = std::env::temp_dir().join(format!("gliscor-login-replace-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("session");
        let next = root.join("next");
        fs::write(&path, "ACTIVE=1\n").unwrap();
        fs::write(&next, "ACTIVE=1\n").unwrap();
        let mut session = Session::start(Seat::login(&path).unwrap()).unwrap();
        let sample = session.guarded(|_| {
            fs::rename(next, &path).unwrap();
            Ok(80)
        });
        assert_eq!(sample, Err(Error::Session));
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
