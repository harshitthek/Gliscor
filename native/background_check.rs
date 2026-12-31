//! Windows release-build check. No settings, startup registration, HID, or system writes.
//! This is a single-process Preview budget. Live also needs the laptop process-tree check.
use super::{Desktop, Kind, Mode};
use crate::{editor::Editing, wake, AppWindow, Desk};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::Cell,
    io::Write,
    os::windows::io::AsRawHandle,
    rc::Rc,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{
    ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
    Threading::{GetCurrentProcess, SetEvent},
};

fn private_bytes() -> usize {
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 { cb: size, ..Default::default() };
    let address = std::ptr::addr_of_mut!(counters).cast();
    assert_ne!(unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), address, size) }, 0);
    assert!(counters.PrivateWorkingSetSize > 0);
    counters.PrivateWorkingSetSize
}

enum Step {
    Open,
    Minimized,
    Hidden(slint::Weak<AppWindow>),
    Restoring,
}

pub fn verify() -> Result<(), Box<dyn std::error::Error>> {
    let d = Desktop::new(Editing::default(), wake::event()?, None)?;
    d.open()?;
    assert!(d.hide().is_err());
    d.configure(Mode::default().with_kind(Kind::Tray), false)?;
    let original = d.editing.borrow().state.clone();
    let mut log = std::fs::File::create("background-profile.csv")?;
    writeln!(log, "cycle,state,private_working_set_bytes")?;
    let timer = Timer::default();
    let completed = Rc::new(Cell::new(false));
    let done = completed.clone();
    let mut cycle = 1u32;
    let mut step = Step::Open;
    let mut since = Instant::now();
    timer.start(TimerMode::Repeated, Duration::from_millis(350), move || {
        assert!(since.elapsed() < Duration::from_secs(10), "Window transition timed out");
        assert!(std::sync::Arc::ptr_eq(&original, &d.editing.borrow().state));
        assert!(!d.editing.borrow().snapshot().live);
        match &step {
            Step::Open => {
                assert!(d.poll.running());
                if cycle == 1 {
                    // Use real Slint callbacks without reserving any system shortcuts.
                    d.tray.invoke_customize();
                    assert_eq!(d.editing.borrow().modal, "tray-keys");
                    let window = d.window.borrow();
                    let ui = window.as_ref().unwrap();
                    let desk = ui.global::<Desk>();
                    desk.set_show_key(desk.get_pause_key());
                    desk.invoke_save_background();
                    assert!(desk.get_shortcut_error().contains("different"));
                    assert_eq!(d.editing.borrow().background.kind, Kind::Tray);
                    assert!(d.hide().is_err());
                    desk.invoke_reset_background();
                    assert_eq!((desk.get_show_key(), desk.get_pause_key()), (26, 16));
                    assert!(desk.get_shortcut_error().is_empty());
                    desk.invoke_act("cancel".into(), 0);
                    assert!(d.editing.borrow().modal.is_empty());
                }
                let window = d.window.borrow();
                let ui = window.as_ref().unwrap();
                assert!(ui.window().is_visible());
                writeln!(log, "{cycle},open,{}", private_bytes()).unwrap();
                ui.window().set_minimized(true);
                step = Step::Minimized;
            }
            Step::Minimized => {
                let weak = {
                    let window = d.window.borrow();
                    let ui = window.as_ref().unwrap();
                    if !ui.window().is_minimized() {
                        return;
                    }
                    ui.as_weak()
                };
                writeln!(log, "{cycle},minimized,{}", private_bytes()).unwrap();
                d.editing.borrow_mut().act("width", 18).unwrap();
                assert!(d.hide().is_err());
                assert_eq!(d.editing.borrow().pending.unwrap().left.width, 18);
                d.editing.borrow_mut().act("discard", 0).unwrap();
                d.tray.invoke_toggle();
                step = Step::Hidden(weak);
            }
            Step::Hidden(old) => {
                assert!(d.window.borrow().is_none() && !d.poll.running());
                assert!(old.upgrade().is_none(), "Settings window is still retained");
                let bytes = private_bytes();
                writeln!(log, "{cycle},background,{bytes}").unwrap();
                assert!(bytes < 20 * 1024 * 1024, "Background Preview uses {bytes} private bytes");
                // An unloaded window must not stop the recognizer or change mode.
                let mut state = original.lock().unwrap();
                let volume = state.view.volume.unwrap();
                let points = if volume >= 50 { [0.25, 0.50, 0.75] } else { [0.75, 0.50, 0.25] };
                for y in points {
                    let contact = crate::gesture::Touch { id: 1, x: 0.02, y };
                    let frame = crate::gesture::Frame { touches: vec![contact], blocked: false };
                    assert!(!state.receive(Ok(frame), Instant::now()));
                }
                state.receive(Ok(crate::gesture::Frame::default()), Instant::now());
                assert_ne!(state.view.volume, Some(volume));
                drop(state);
                if cycle.is_multiple_of(2) {
                    d.tray.invoke_toggle();
                } else {
                    assert_ne!(unsafe { SetEvent(d.restore.as_raw_handle()) }, 0);
                }
                step = Step::Restoring;
            }
            Step::Restoring => {
                if d.window.borrow().is_none() {
                    return;
                }
                assert!(d.poll.running());
                if cycle == 5 {
                    d.configure(Mode::default(), false).unwrap();
                    assert!(d.watcher.borrow().is_none());
                    done.set(true);
                    d.tray.invoke_exit_app();
                    return;
                }
                cycle += 1;
                step = Step::Open;
            }
        }
        since = Instant::now();
    });
    slint::run_event_loop_until_quit()?;
    if !completed.get() {
        return Err("Background verification exited before five complete cycles".into());
    }
    Ok(())
}
