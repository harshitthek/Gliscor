//! The same blocking thread owns the event, hotkeys and message queue across edits.
use crate::{background::Mode, gesture::zones::Shortcut};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    ptr::null_mut,
    rc::Rc,
    sync::mpsc,
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, SetEvent, INFINITE},
    UI::{
        Input::KeyboardAndMouse::{
            RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
        },
        WindowsAndMessaging::{
            MsgWaitForMultipleObjectsEx, PeekMessageW, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
            WM_HOTKEY,
        },
    },
};

#[derive(Debug, PartialEq, Eq)]
pub enum Wake {
    Restore,
    Toggle(i32),
    Pause(i32),
    Failed,
}

struct Registration(i32);

impl Registration {
    fn new(id: i32, key: Shortcut) -> Result<Self, String> {
        let mut modifiers = MOD_NOREPEAT | if key.ctrl { MOD_CONTROL } else { MOD_ALT };
        if key.shift {
            modifiers |= MOD_SHIFT;
        }
        if unsafe { RegisterHotKey(null_mut(), id, modifiers, u32::from(key.key)) } == 0 {
            let name = crate::presenter::chord(key);
            return Err(format!("Windows could not register {name}. Try another shortcut."));
        }
        Ok(Self(id))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        unsafe { UnregisterHotKey(null_mut(), self.0) };
    }
}

// Reusing the registration by chord lets either action change independently,
// including swapping the two actions. A failed edit drops only new reservations.
type Binding<T> = (Shortcut, i32, Rc<T>);

fn replace<T>(
    active: &mut Vec<Binding<T>>,
    mode: Mode,
    acquire: impl Fn(i32, Shortcut) -> Result<T, String>,
    persist: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut next = Vec::new();
    for key in mode.keys().into_iter().flatten() {
        if let Some(entry) = active.iter().find(|entry| entry.0 == key) {
            next.push(entry.clone());
        } else {
            // At most two old and two new reservations coexist.
            let id = (1..=4).find(|i| !active.iter().chain(&next).any(|entry| entry.1 == *i)).unwrap();
            next.push((key, id, Rc::new(acquire(id, key)?)));
        }
    }
    persist()?;
    *active = next;
    Ok(())
}

pub fn event() -> io::Result<OwnedHandle> {
    let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

struct Change {
    mode: Mode,
    path: Option<PathBuf>,
    revision: i32,
    reply: mpsc::Sender<Result<(), String>>,
}

pub struct Watcher {
    stop: OwnedHandle,
    update: OwnedHandle,
    changes: mpsc::Sender<Change>,
    worker: Option<JoinHandle<()>>,
}

impl Watcher {
    pub fn start(restore: OwnedHandle, send: impl Fn(Wake) + Send + 'static) -> io::Result<Self> {
        let stop = event()?;
        let update = event()?;
        let cancel = stop.try_clone()?;
        let changed = update.try_clone()?;
        let (changes, requests) = mpsc::channel();
        let worker = thread::Builder::new().name("tray".into()).spawn(move || {
            let handles = [cancel.as_raw_handle(), restore.as_raw_handle(), changed.as_raw_handle()];
            wait(handles, requests, send);
        })?;
        Ok(Self { stop, update, changes, worker: Some(worker) })
    }

    pub fn configure(&self, mode: Mode, path: Option<PathBuf>, revision: i32) -> Result<(), String> {
        let (reply, result) = mpsc::channel();
        self.changes.send(Change { mode, path, revision, reply }).map_err(|e| e.to_string())?;
        if unsafe { SetEvent(self.update.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        result.recv().map_err(|e| e.to_string())?
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe { SetEvent(self.stop.as_raw_handle()) };
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn wait(handles: [HANDLE; 3], requests: mpsc::Receiver<Change>, send: impl Fn(Wake)) {
    let mut active = Vec::new();
    let mut revision = 0;
    let mut msg = MSG::default();
    loop {
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(3, handles.as_ptr(), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        match result {
            WAIT_OBJECT_0 => return,
            1 => send(Wake::Restore),
            2 => {
                for change in requests.try_iter() {
                    let result = replace(&mut active, change.mode, Registration::new, || {
                        if let Some(path) = change.path {
                            change.mode.save(&path).map_err(|e| format!("Could not save shortcuts: {e}"))?;
                        }
                        Ok(())
                    });
                    if result.is_ok() {
                        // A queued key from the old pair must never invoke a newly assigned action.
                        while unsafe { PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) }
                            != 0
                        {}
                        revision = change.revision;
                    }
                    let _ = change.reply.send(result);
                }
            }
            3 => {
                if unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0
                    && msg.message == WM_HOTKEY
                {
                    match active.iter().position(|entry| entry.1 as usize == msg.wParam) {
                        Some(0) => send(Wake::Toggle(revision)),
                        Some(1) => send(Wake::Pause(revision)),
                        _ => {}
                    }
                }
            }
            _ => {
                send(Wake::Failed);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background::Kind;
    use std::time::Duration;

    #[test]
    fn changing_one_key_swapping_and_failed_edits_keep_the_existing_reservations() {
        let mut active = Vec::new();
        let first = Mode::default().with_kind(Kind::Keys);
        let tracked = Rc::new(());
        let acquire = |_: i32, _: Shortcut| Ok(tracked.clone());
        let ok = || Ok(());
        replace(&mut active, first, acquire, ok).unwrap();
        let first_id = active[0].1;
        let second_id = active[1].1;
        let custom = Mode::from_choices((1, 26), (2, 2)).unwrap();
        let reserve = |_, key| {
            assert_eq!(key, custom.pair[1]);
            Ok(tracked.clone())
        };
        replace(&mut active, custom, reserve, ok).unwrap();
        assert_eq!(active[0].1, first_id);
        assert_ne!(active[1].1, second_id);
        let mut swap = custom;
        swap.pair.swap(0, 1);
        replace(&mut active, swap, |_, _| panic!("already held"), ok).unwrap();
        assert_eq!(active[1].1, first_id);
        let other = Mode::from_choices((2, 4), (3, 8)).unwrap();
        let conflict = |_, key| {
            if key == other.pair[1] {
                Err("busy".to_string())
            } else {
                Ok(tracked.clone())
            }
        };
        assert_eq!(replace(&mut active, other, conflict, ok).unwrap_err(), "busy");
        assert_eq!(Rc::strong_count(&tracked), 3);
        assert!(replace(&mut active, other, acquire, || Err("disk".into())).is_err());
        assert_eq!(Rc::strong_count(&tracked), 3);
        assert_eq!([active[0].0, active[1].0], swap.pair);
        replace(&mut active, swap.with_kind(Kind::Tray), |_, _| panic!("tray only"), ok).unwrap();
        assert_eq!(Rc::strong_count(&tracked), 1);
    }

    #[test]
    fn second_launch_wakes_without_a_window_or_keyboard_registration() {
        let restore = event().unwrap();
        let (tx, rx) = mpsc::channel();
        let worker = Watcher::start(restore.try_clone().unwrap(), move |wake| {
            tx.send(wake).unwrap();
        })
        .unwrap();
        for revision in 1..=3 {
            worker.configure(Mode::default().with_kind(Kind::Tray), None, revision).unwrap();
            assert_ne!(unsafe { SetEvent(restore.as_raw_handle()) }, 0);
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), Wake::Restore);
        }
        drop(worker);
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected)));
    }
}
