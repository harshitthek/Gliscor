//! Windows release-build check. No settings, startup registration, HID, or system writes.
//! The supervised check also measures descendants and starts a second executable.
use super::{Desktop, Kind, Mode};
use crate::{
    editor::Editing,
    gesture::{Frame, Touch},
    input, AppWindow, Desk, Instance,
};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::Cell,
    io::Write,
    os::windows::io::AsRawHandle,
    rc::Rc,
    sync::{atomic::Ordering, mpsc},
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
    // Use production activation without ever opening the user's real mutex or settings.
    let name = |pid: u32| format!("Gliscor-Preview-check-{pid}");
    let argument = std::env::args_os().nth(2);
    let supervised = argument.as_deref() == Some(std::ffi::OsStr::new("--profile-tree"));
    if let Some(target) = argument.filter(|_| !supervised) {
        let pid = target.to_str().ok_or("Invalid Preview PID")?.parse::<u32>()?;
        if Instance::acquire(&name(pid))?.is_some() {
            return Err("Second launch did not find the Preview instance".into());
        }
        return Ok(());
    }
    let instance = Instance::acquire(&name(std::process::id()))?.ok_or("Preview instance already running")?;
    let d = Desktop::new(Editing::default(), instance.1.try_clone()?, None)?;
    d.open()?;
    assert!(d.hide().is_err());
    d.configure(Mode::default().with_kind(Kind::Tray), false)?;
    let original = d.editing.borrow().state.clone();
    let mut changed = d.contact_handler();
    let (wake, outputs) = mpsc::sync_channel(1);
    let mut log = std::fs::File::create("background-profile.csv")?;
    writeln!(log, "cycle,state,private_working_set_bytes")?;
    let timer = Timer::default();
    let completed = Rc::new(Cell::new(false));
    let done = completed.clone();
    let mut cycle = 1u32;
    let mut step = Step::Open;
    let mut since = Instant::now();
    timer.start(TimerMode::Repeated, Duration::from_millis(350), move || {
        let waiting = supervised && !cycle.is_multiple_of(2) && matches!(step, Step::Restoring);
        let limit = if waiting { 45 } else { 10 };
        assert!(since.elapsed() < Duration::from_secs(limit), "Window transition timed out");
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
                assert!(bytes < 20 * 1024 * 1024, "Background Preview uses {bytes} private bytes");
                assert!(!d.visible.load(Ordering::Acquire));
                // Substitute only the HID reader. Keep the listener's real frame
                // delivery and the same Slint contact callback through every cycle.
                let (volume, epoch) = {
                    let state = original.lock().unwrap();
                    (state.view.volume.unwrap(), state.signals.epoch())
                };
                let points = if volume >= 50 { [0.25, 0.50, 0.75] } else { [0.75, 0.50, 0.25] };
                let swipe =
                    points.map(|y| Frame { touches: vec![Touch { id: 1, x: 0.02, y }], blocked: false });
                for frame in swipe.into_iter().chain([Frame::default()]) {
                    let time = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } as u32;
                    input::dispatch_input(
                        &original,
                        &wake,
                        epoch,
                        time,
                        |frames| frames.deliver(7, Some(frame)),
                        &mut changed,
                    );
                }
                let state = original.lock().unwrap();
                assert_eq!(state.view.volume, Some(if volume >= 50 { volume - 30 } else { volume + 30 }));
                assert!(state.view.touches.is_empty() && !state.view.live);
                assert_eq!(outputs.try_recv(), Err(mpsc::TryRecvError::Empty));
                drop(state);
                // This row tells the observer the window is gone and the swipe completed.
                writeln!(log, "{cycle},background,{bytes}").unwrap();
                if cycle.is_multiple_of(2) {
                    d.tray.invoke_toggle();
                } else if !supervised {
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
