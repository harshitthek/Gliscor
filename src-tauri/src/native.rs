#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Windows desktop entry point built by native/Cargo.toml.
use gliscor_core::gesture;
mod config;
#[path = "../../native/editor.rs"]
mod editor;
mod input;
mod lifecycle;
mod output;
#[path = "../../native/paint.rs"]
mod paint;
#[path = "../../native/presenter.rs"]
mod presenter;
mod runtime;
#[cfg(test)]
#[path = "../../native/services.rs"]
mod services;
mod session;
#[path = "../../native/verify.rs"]
mod verify;

slint::include_modules!();

use editor::{Editing, Storage};
use slint::winit_030::{
    winit::{
        dpi::{PhysicalPosition, PhysicalSize},
        event::{ElementState, WindowEvent},
        keyboard::{KeyCode, PhysicalKey},
        window::Window as WinitWindow,
    },
    EventResult, WinitWindowAccessor,
};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject},
    UI::WindowsAndMessaging::{
        MessageBoxW, SystemParametersInfoW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK,
        SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST,
    },
};

fn notice(message: &str, icon: u32) {
    let text: Vec<u16> = message.encode_utf16().chain([0]).collect();
    let title: Vec<u16> = "Gliscor\0".encode_utf16().collect();
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | icon);
    }
}

struct Instance(HANDLE, HANDLE);

impl Instance {
    fn acquire() -> std::io::Result<Option<Self>> {
        // Share the Tauri single-instance mutex: two HID listeners could
        // otherwise deliver the same gesture twice. No window-title matching.
        let mutex: Vec<u16> = "dev.harshitthek.glider-sim\0".encode_utf16().collect();
        let wake: Vec<u16> = "dev.harshitthek.glider-slint-show\0".encode_utf16().collect();
        unsafe {
            let event = CreateEventW(std::ptr::null(), 0, 0, wake.as_ptr());
            if event.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let has_slint_listener = GetLastError() == ERROR_ALREADY_EXISTS;
            let lock = CreateMutexW(std::ptr::null(), 0, mutex.as_ptr());
            let error = GetLastError();
            let instance = Self(lock, event);
            if lock.is_null() {
                return Err(std::io::Error::from_raw_os_error(error as i32));
            }
            if error == ERROR_ALREADY_EXISTS {
                // Tauri owns the same mutex but cannot receive the Slint event.
                if has_slint_listener {
                    if SetEvent(event) == 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                } else {
                    drop(instance);
                    notice("Gliscor is already running. Open it from the Windows tray.", MB_ICONINFORMATION);
                }
                return Ok(None);
            }
            Ok(Some(instance))
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                CloseHandle(self.0);
            }
            CloseHandle(self.1);
        }
    }
}

fn preferences(base: &Path) -> (config::Config, Option<(gesture::Settings, bool)>) {
    let path = base.join("settings.json");
    let shared = config::Config::new(path.clone());
    // Never bypass recovery or replace existing Tauri settings with a trial copy.
    let saved = if matches!(path.try_exists(), Ok(false)) {
        let trial = config::Config::new(base.join("slint").join("settings.json"));
        trial.load().map(|(settings, _)| (settings, false))
    } else {
        shared.load()
    };
    (shared, saved)
}

#[test]
fn both_desktops_share_settings_without_overwriting_the_trial() {
    use gesture::zones::{Binding, Media, Zones};
    use std::fs;

    let base = std::env::temp_dir().join(format!("gliscor-switch-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let path = base.join("settings.json");
    let trial_path = base.join("slint").join("settings.json");
    let tauri = config::Config::new(path.clone());
    let trial = config::Config::new(trial_path.clone());
    let zones = Zones { top: Binding::Media(Media::Seek), ..Zones::default() };
    let mut settings = gesture::Settings { zones, remember_live: true, ..Default::default() };

    assert_eq!(preferences(&base).1, Some((gesture::Settings::default(), false)));
    trial.save(settings, true, false).unwrap();
    let original = fs::read(&trial_path).unwrap();
    let (slint, saved) = preferences(&base);
    assert_eq!(saved, Some((settings, false)));
    assert!(!path.exists());

    settings.hold = true;
    settings.cursor.right.enabled = false;
    slint.save(settings, false, false).unwrap();
    assert_eq!(tauri.load(), Some((settings, false)));
    tauri.save(settings, true, false).unwrap();
    assert_eq!(preferences(&base).1, Some((settings, true)));

    fs::write(&path, b"{").unwrap();
    assert_eq!(preferences(&base).1, None);
    assert!(slint.save(settings, false, false).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"{");
    assert_eq!(fs::read(&trial_path).unwrap(), original);
    fs::remove_file(path).unwrap();
    fs::remove_file(trial_path).unwrap();
    fs::remove_dir(base.join("slint")).unwrap();
    fs::remove_dir(base).unwrap();
}

fn load() -> Result<Editing, String> {
    let base = PathBuf::from(std::env::var_os("APPDATA").ok_or("No roaming configuration folder")?)
        .join("dev.harshitthek.glider");
    let program = config::sign_in_program()?;
    let startup = program.is_enabled().ok();
    Ok(load_from(&base, program, startup))
}

fn load_from(base: &Path, program: auto_launch::AutoLaunch, startup: Option<bool>) -> Editing {
    let (file, saved) = preferences(base);
    let state = runtime::Shared::default();
    {
        let mut guard = state.lock().unwrap();
        if let Some((settings, live)) = saved {
            guard.configure(settings, live);
        } else {
            guard.view.recovery = true;
        }
        match startup {
            Some(enabled) => {
                file.lock.lock().unwrap().enabled = Some(enabled);
                guard.view.settings.startup = enabled;
            }
            None => {
                let settings = guard.view.settings;
                guard.configure(settings, false);
                guard.view.error = Some("Could not check startup settings. Started in Preview.");
            }
        }
    }
    Editing { state, storage: Some(Storage { file, program }), ..Default::default() }
}

fn appearance(ui: &AppWindow) {
    use windows_sys::Win32::UI::Accessibility::HIGHCONTRASTW;
    let mut contrast = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        dwFlags: 0,
        lpszDefaultScheme: std::ptr::null_mut(),
    };
    let mut animate = 1i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            std::ptr::addr_of_mut!(contrast).cast(),
            0,
        );
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, std::ptr::addr_of_mut!(animate).cast(), 0);
    }
    ui.global::<Desk>().set_contrast(contrast.dwFlags & 1 != 0);
    ui.global::<Desk>().set_still(animate == 0);
}

// Winit reports the client and frame in physical pixels. Keep the complete
// frame above the taskbar, including on monitors to the left of the primary.
fn fit_axis(origin: i32, limit: i32, outer: u32, inner: u32) -> (i32, u32) {
    let space = limit.saturating_sub(origin).max(1) as u32;
    let border = outer.saturating_sub(inner);
    let client = inner.min(space.saturating_sub(border)).max(1);
    (origin + (space.saturating_sub(client.saturating_add(border)) / 2) as i32, client)
}

fn initial_frame(window: &WinitWindow) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    };

    let pos = window.current_monitor()?.position();
    let point = POINT { x: pos.x, y: pos.y };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let handle = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    if !unsafe { GetMonitorInfoW(handle, &mut info) }.as_bool() {
        return None;
    }
    let area = info.rcWork;
    let outer = window.outer_size();
    let inner = window.inner_size();
    let (x, width) = fit_axis(area.left, area.right, outer.width, inner.width);
    let (y, height) = fit_axis(area.top, area.bottom, outer.height, inner.height);
    Some((PhysicalPosition::new(x, y), PhysicalSize::new(width, height)))
}

fn place_initial_window(window: &WinitWindow) {
    let Some((position, size)) = initial_frame(window) else { return };
    if size != window.inner_size() {
        let _ = window.request_inner_size(size);
    }
    window.set_outer_position(position);
}

#[test]
fn startup_fits_the_full_frame_inside_the_work_area() {
    assert_eq!(fit_axis(0, 720, 677, 630), (21, 630));
    assert_eq!(fit_axis(40, 640, 677, 630), (40, 553));
    assert_eq!(fit_axis(-1366, 0, 936, 920), (-1151, 920));
    assert_eq!(fit_axis(0, 0, 47, 0), (0, 1));
}

fn show(ui: &AppWindow) {
    let _ = ui.show();
    ui.window().set_minimized(false);
    ui.window().with_winit_window(|w| w.focus_window());
}

fn refresh(ui: &AppWindow, editing: &Editing) {
    presenter::present(ui, editing, &editing.snapshot());
}

fn dispatch(ui: &AppWindow, context: &RefCell<Editing>, name: &str, n: i32) {
    let mut editing = context.borrow_mut();
    editing.error = editing.act(name, n).err().unwrap_or_default();
    drop(editing);
    ui.invoke_sample(true);
}

fn bind_controls(ui: &AppWindow, context: Rc<RefCell<Editing>>) {
    let weak = ui.as_weak();
    let state = context.clone();
    let previous = RefCell::new(None);
    ui.on_sample(move |force| {
        let Some(ui) = weak.upgrade() else { return };
        if !force && (ui.window().is_minimized() || !ui.window().is_visible()) {
            return;
        }
        let editing = state.borrow();
        let snapshot = editing.snapshot();
        if force || previous.borrow().as_ref() != Some(&snapshot) {
            presenter::present(&ui, &editing, &snapshot);
            previous.replace(Some(snapshot));
        }
    });
    let weak = ui.as_weak();
    ui.global::<Desk>().on_find_choice(presenter::find_choice);
    ui.global::<Desk>().on_act(move |name, value| {
        if let Some(ui) = weak.upgrade() {
            dispatch(&ui, &context, name.as_str(), value);
        }
    });
}

fn wire(ui: &AppWindow, context: Rc<RefCell<Editing>>, capture: bool) {
    let weak = ui.as_weak();
    let mut first_draw = true;
    ui.window().on_winit_window_event(move |window, ev| {
        // show() can return before Winit creates the native frame. Fit it
        // on the first redraw only, so later moves and resizes stay put.
        if first_draw && matches!(ev, WindowEvent::RedrawRequested) {
            first_draw = false;
            window.with_winit_window(place_initial_window);
        }
        if capture {
            return EventResult::Propagate;
        }
        let Some(ui) = weak.upgrade() else { return EventResult::Propagate };
        match ev {
            WindowEvent::Focused(focused) => {
                if *focused {
                    appearance(&ui);
                } else {
                    // Winit renders Slint popups inside this window. Moving
                    // focus into the list does not deactivate the OS window.
                    ui.invoke_dismiss_picker();
                }
                context.borrow_mut().focus(*focused);
                ui.invoke_sample(true);
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.physical_key == PhysicalKey::Code(KeyCode::Escape) =>
            {
                if !event.repeat && !ui.invoke_dismiss_picker() {
                    dispatch(&ui, &context, "cancel", 0);
                }
                return EventResult::PreventDefault;
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

// Present contact transitions and the first level change without waiting
// for a poll. Subsequent motion uses the existing refresh cadence.
#[derive(Default)]
struct ContactWake {
    count: usize,
    initial: Option<(Option<i32>, Option<i32>)>,
}

impl ContactWake {
    fn observe(&mut self, count: usize, volume: Option<i32>, brightness: Option<i32>) -> bool {
        let levels = (volume, brightness);
        if count != self.count {
            self.count = count;
            self.initial = (count == 1).then_some(levels);
            return true;
        }
        if self.initial.is_some_and(|start| levels != start) {
            self.initial = None;
            return true;
        }
        false
    }
}

fn run(capture: bool) -> Result<(), Box<dyn std::error::Error>> {
    let instance = if capture {
        None
    } else {
        let Some(lock) = Instance::acquire()? else { return Ok(()) };
        Some(lock)
    };
    let editing = if capture { Editing::default() } else { load()? };
    let context = Rc::new(RefCell::new(editing));
    let ui = AppWindow::new()?;
    paint::install(&ui);
    ui.global::<Desk>().set_keys(presenter::key_names());
    ui.global::<Desk>().set_notices(include_str!("../../THIRD-PARTY-NOTICES.txt").into());
    appearance(&ui);
    refresh(&ui, &context.borrow());
    bind_controls(&ui, context.clone());
    wire(&ui, context.clone(), capture);
    if capture {
        return verify::capture(ui, context);
    }
    let tray = Tray::new()?;
    let weak = ui.as_weak();
    tray.on_restore(move || {
        if let Some(ui) = weak.upgrade() {
            show(&ui);
        }
    });
    let weak = ui.as_weak();
    let state = context.clone();
    tray.on_pause(move || {
        if let Some(ui) = weak.upgrade() {
            dispatch(&ui, &state, "pause", 0);
        }
    });
    tray.on_exit_app(|| {
        let _ = slint::quit_event_loop();
    });
    tray.set_shown(true);
    ui.window().on_close_requested(|| {
        let _ = slint::quit_event_loop();
        slint::CloseRequestResponse::HideWindow
    });
    ui.show()?;
    let mut contact = ContactWake::default();
    let queued = Arc::new(AtomicBool::new(false));
    let weak = ui.as_weak();
    runtime::start(context.borrow().state.clone(), move |count, volume, brightness| {
        if !contact.observe(count, volume, brightness) || queued.swap(true, Ordering::AcqRel) {
            return;
        }
        let pending = queued.clone();
        // Read the latest complete snapshot on the UI thread, never replay
        // a captured frame after a lift or a switch back to Preview.
        if weak
            .upgrade_in_event_loop(move |ui| {
                pending.store(false, Ordering::Release);
                ui.invoke_sample(false);
            })
            .is_err()
        {
            queued.store(false, Ordering::Release);
        }
    });
    let timer = Timer::default();
    let weak = ui.as_weak();
    timer.start(TimerMode::Repeated, Duration::from_millis(40), move || {
        let Some(ui) = weak.upgrade() else { return };
        if instance.as_ref().is_some_and(|i| unsafe { WaitForSingleObject(i.1, 0) == WAIT_OBJECT_0 }) {
            show(&ui);
        }
        ui.invoke_sample(false);
    });
    slint::run_event_loop()?;
    Ok(())
}

fn verification_error(message: &str) {
    eprintln!("{message}");
    // A Windows GUI executable may have no stderr, even in a test run.
    let _ = std::fs::write("verification-error.txt", message);
}

fn main() {
    let argument = std::env::args_os().nth(1);
    if argument.as_deref() == Some(std::ffi::OsStr::new(output::probe::MODE)) {
        output::probe::serve();
        return;
    }
    let capture = argument.as_deref() == Some(std::ffi::OsStr::new("--verify-ui"));
    if capture {
        std::panic::set_hook(Box::new(|info| verification_error(&info.to_string())));
    }
    if let Err(err) = run(capture) {
        if capture {
            verification_error(&err.to_string());
        } else {
            notice(&format!("Gliscor could not start.\n\n{err}"), MB_ICONERROR);
        }
        std::process::exit(1);
    }
}
