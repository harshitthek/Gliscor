//! A provider can block even before an enumerator with a timeout exists.
//! Keep COM in a read-only mode of this executable. Only one command is
//! outstanding per pipe, so a timed-out process cannot answer a later read.
use super::monitor::Reader;
use serde::{Deserialize, Serialize};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::mpsc::{sync_channel, Receiver},
    thread,
    time::Duration,
};

pub const MODE: &str = "--gliscor-level-reader";
const CREATE_NO_WINDOW: u32 = 0x08000000;
const DEADLINE: Duration = Duration::from_secs(4);
const VOLUME: u8 = b'V';
const BRIGHTNESS: u8 = b'B';
const WAIT: u8 = b'W';

#[derive(Debug, Serialize, Deserialize)]
enum Reply {
    Volume(Option<(i32, bool)>),
    Brightness(Option<i32>),
    Changed(Option<bool>),
}

// The main thread watches stdin independently of COM. If the parent exits,
// EOF ends this process even when its provider thread is blocked.
pub fn serve() {
    let (send, commands) = sync_channel(1);
    thread::spawn(move || {
        let mut reader = None;
        for command in commands {
            if reader.is_none() {
                reader = Reader::new();
            }
            let reply = match command {
                VOLUME => Reply::Volume(reader.as_ref().and_then(Reader::volume)),
                BRIGHTNESS => Reply::Brightness(reader.as_mut().and_then(Reader::brightness)),
                WAIT => Reply::Changed(reader.as_mut().and_then(Reader::changed)),
                _ => break,
            };
            let mut out = io::stdout().lock();
            if serde_json::to_writer(&mut out, &reply).is_err()
                || out.write_all(b"\n").is_err()
                || out.flush().is_err()
            {
                break;
            }
        }
    });
    for byte in io::stdin().lock().bytes() {
        let Ok(command) = byte else { break };
        if send.send(command).is_err() {
            break;
        }
    }
}

struct Process {
    child: Child,
    replies: Receiver<Reply>,
}

impl Process {
    fn spawn() -> io::Result<Self> {
        let child = Command::new(std::env::current_exe()?)
            .arg(MODE)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (send, replies) = sync_channel(1);
        let mut process = Self { child, replies };
        let output = process.child.stdout.take().expect("piped reader stdout");
        thread::Builder::new().spawn(move || {
            for line in BufReader::new(output).lines() {
                let Some(reply) = line.ok().and_then(|s| serde_json::from_str(&s).ok()) else { break };
                if send.send(reply).is_err() {
                    break;
                }
            }
        })?;
        Ok(process)
    }

    fn query(&mut self, command: u8, timeout: Duration) -> Option<Reply> {
        self.child.stdin.as_mut()?.write_all(&[command]).ok()?;
        self.replies.recv_timeout(timeout).ok()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
pub struct Probe {
    process: Option<Process>,
}

impl Probe {
    fn query(&mut self, command: u8) -> Option<Reply> {
        self.request(command, DEADLINE, Process::spawn)
    }

    fn request(
        &mut self,
        command: u8,
        timeout: Duration,
        spawn: impl FnOnce() -> io::Result<Process>,
    ) -> Option<Reply> {
        if self.process.is_none() {
            self.process = spawn().ok();
        }
        let result = self.process.as_mut()?.query(command, timeout);
        if result.is_none() {
            // Terminate and reap before the next request starts a fresh reader.
            self.process = None;
        }
        result
    }

    pub fn volume(&mut self) -> Option<(i32, bool)> {
        match self.query(VOLUME) {
            Some(Reply::Volume(value)) => value,
            _ => None,
        }
    }

    pub fn brightness(&mut self) -> Option<i32> {
        match self.query(BRIGHTNESS) {
            Some(Reply::Brightness(value)) => value,
            _ => None,
        }
    }

    pub fn changed(&mut self) -> Option<bool> {
        self.process.as_ref()?;
        match self.query(WAIT) {
            Some(Reply::Changed(value)) => value,
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A subprocess of the test binary. Keep stdin open but never answer.
    #[test]
    fn unresponsive_fixture() {
        if std::env::var_os("GLISCOR_READER_FIXTURE").is_some() {
            io::copy(&mut io::stdin().lock(), &mut io::sink()).unwrap();
        }
    }

    fn fixture(replies: Receiver<Reply>) -> io::Result<Process> {
        let child = Command::new(std::env::current_exe()?)
            .args(["--exact", "output::probe::tests::unresponsive_fixture"])
            .env("GLISCOR_READER_FIXTURE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Process { child, replies })
    }

    #[test]
    fn a_timeout_drops_the_old_pipe_and_the_next_read_restarts() {
        let mut probe = Probe::default();
        let (stale, blocked) = sync_channel(1);
        let old = fixture(blocked).unwrap();
        assert!(probe.request(BRIGHTNESS, Duration::ZERO, || Ok(old)).is_none());
        assert!(probe.process.is_none());
        assert!(stale.send(Reply::Brightness(Some(99))).is_err());
        let (fresh, ready) = sync_channel(1);
        fresh.send(Reply::Brightness(Some(42))).unwrap();
        let result = probe.request(BRIGHTNESS, DEADLINE, || fixture(ready));
        assert!(matches!(result, Some(Reply::Brightness(Some(42)))));
    }
}
