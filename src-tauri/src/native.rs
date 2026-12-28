#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Opt-in Windows entry point built only by native/Cargo.toml.
use gliscor::gesture;
mod config;
mod input;
mod lifecycle;
mod output;
mod runtime;
mod session;
#[path = "../../native/editor.rs"]
mod editor;
#[path = "../../native/presenter.rs"]
mod presenter;
#[path = "../../native/verify.rs"]
mod verify;

slint::include_modules!();

use editor::{Editing, Storage};
use slint::winit_030::{
    winit::{event::{ElementState, WindowEvent}, keyboard::{KeyCode, ModifiersState, PhysicalKey}},
    EventResult, WinitWindowAccessor,
};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject},
    UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST},
};

struct Instance(HANDLE, HANDLE);

impl Instance {
    fn acquire() -> std::io::Result<Option<Self>> {
        // Share the Tauri single-instance mutex: two HID listeners could
        // otherwise deliver the same gesture twice. No window-title matching.
        let mutex: Vec<u16> = "dev.harshitthek.glider-sim\0".encode_utf16().collect();
        let wake: Vec<u16> = "dev.harshitthek.glider-slint-show\0".encode_utf16().collect();
        unsafe {
            let event = CreateEventW(std::ptr::null(), 0, 0, wake.as_ptr());
            if event.is_null() { return Err(std::io::Error::last_os_error()); }
            let lock = CreateMutexW(std::ptr::null(), 0, mutex.as_ptr());
            let error = GetLastError();
            let instance = Self(lock, event);
            if lock.is_null() { return Err(std::io::Error::from_raw_os_error(error as i32)); }
            if error == ERROR_ALREADY_EXISTS {
                SetEvent(event);
                return Ok(None);
            }
            Ok(Some(instance))
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() { CloseHandle(self.0); }
            CloseHandle(self.1);
        }
    }
}

fn load() -> Result<Editing, String> {
    let base = PathBuf::from(std::env::var_os("APPDATA").ok_or("No roaming configuration folder")?)
        .join("dev.harshitthek.glider");
    let path = base.join("slint").join("settings.json");
    let first = !path.try_exists().map_err(|e| e.to_string())?;
    let file = config::Config::new(path);
    let program = config::sign_in_program()?;
    let state = runtime::Shared::default();
    // Import the previous configuration read-only. A first launch must
    // never inherit Live mode, even if the original installation used it.
    let saved = if first {
        config::Config::new(base.join("settings.json")).load().map(|(settings,_)| (settings,false))
    } else { file.load() };
    {
        let mut guard = state.lock().unwrap();
        if let Some((settings,live)) = saved {
            guard.configure(settings, live);
        } else {
            guard.view.recovery = true;
        }
        match program.is_enabled() {
            Ok(enabled) => {
                file.lock.lock().unwrap().enabled = Some(enabled);
                guard.view.settings.startup = enabled;
            }
            Err(_) => {
                let settings = guard.view.settings;
                guard.configure(settings,false);
                guard.view.error = Some("Could not check startup settings. Started in Preview.");
            }
        }
    }
    Ok(Editing { state, storage:Some(Storage { file,program }), ..Default::default() })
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
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, contrast.cbSize, std::ptr::addr_of_mut!(contrast).cast(), 0);
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, std::ptr::addr_of_mut!(animate).cast(), 0);
    }
    ui.global::<Desk>().set_contrast(contrast.dwFlags & 1 != 0);
    ui.global::<Desk>().set_still(animate == 0);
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
    editing.error = editing.act(name,n).err().unwrap_or_default();
    refresh(ui,&editing);
}

fn key_code(code: KeyCode) -> Option<u8> {
    use KeyCode::*;
    let keys = [
        KeyA,KeyB,KeyC,KeyD,KeyE,KeyF,KeyG,KeyH,KeyI,KeyJ,KeyK,KeyL,KeyM,
        KeyN,KeyO,KeyP,KeyQ,KeyR,KeyS,KeyT,KeyU,KeyV,KeyW,KeyX,KeyY,KeyZ,
    ];
    if let Some(i) = keys.iter().position(|&k| k == code) { return Some(b'A' + i as u8); }
    let digits = [Digit0,Digit1,Digit2,Digit3,Digit4,Digit5,Digit6,Digit7,Digit8,Digit9];
    if let Some(i) = digits.iter().position(|&k| k == code) { return Some(b'0' + i as u8); }
    let f = [F1,F2,F3,F4,F5,F6,F7,F8,F9,F10,F11,F12];
    if let Some(i) = f.iter().position(|&k| k == code) { return Some(0x70 + i as u8); }
    match code {
        ArrowLeft => Some(0x25), ArrowUp => Some(0x26), ArrowRight => Some(0x27), ArrowDown => Some(0x28),
        _ => None,
    }
}

fn wire(ui: &AppWindow, context: Rc<RefCell<Editing>>) {
    let weak = ui.as_weak();
    let state = context.clone();
    ui.global::<Desk>().on_act(move |name, value| {
        if let Some(ui) = weak.upgrade() { dispatch(&ui,&state,name.as_str(),value); }
    });
    let weak = ui.as_weak();
    let mut modifiers = ModifiersState::empty();
    ui.window().on_winit_window_event(move |_,ev| {
        let Some(ui) = weak.upgrade() else { return EventResult::Propagate };
        match ev {
            WindowEvent::Focused(focused) => {
                modifiers = ModifiersState::empty();
                if *focused { appearance(&ui); }
                let mut editing = context.borrow_mut();
                editing.focus(*focused);
                refresh(&ui,&editing);
            }
            WindowEvent::ModifiersChanged(m) => modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if event.physical_key == PhysicalKey::Code(KeyCode::Escape) {
                    if !event.repeat { dispatch(&ui,&context,"cancel",0); }
                    return EventResult::PreventDefault;
                }
                if context.borrow().modal.ends_with("-key") {
                    if let PhysicalKey::Code(code) = event.physical_key {
                        if let Some(key) = key_code(code).filter(|_| !event.repeat && !modifiers.super_key()) {
                            let mut e = context.borrow_mut();
                            e.error = e.shortcut(gesture::zones::Shortcut {
                                key, ctrl: modifiers.control_key(), alt: modifiers.alt_key(), shift: modifiers.shift_key(),
                            }).err().unwrap_or_default();
                            refresh(&ui,&e);
                        }
                    }
                    return EventResult::PreventDefault;
                }
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let capture = std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--verify-ui"));
    let instance = if capture { None } else {
        let Some(lock) = Instance::acquire()? else { return Ok(()) };
        Some(lock)
    };
    let editing = if capture { Editing::default() } else { load()? };
    let context = Rc::new(RefCell::new(editing));
    let ui = AppWindow::new()?;
    ui.global::<Desk>().set_notices(include_str!("../../THIRD-PARTY-NOTICES.txt").into());
    appearance(&ui);
    refresh(&ui, &context.borrow());
    if capture { return verify::capture(ui, context); }
    wire(&ui, context.clone());
    let tray = Tray::new()?;
    let weak = ui.as_weak();
    tray.on_restore(move || { if let Some(ui) = weak.upgrade() { show(&ui); } });
    let weak = ui.as_weak();
    let state = context.clone();
    tray.on_pause(move || {
        if let Some(ui) = weak.upgrade() { dispatch(&ui,&state,"pause",0); }
    });
    tray.on_exit_app(|| { let _ = slint::quit_event_loop(); });
    tray.set_shown(true);
    ui.window().on_close_requested(|| {
        let _ = slint::quit_event_loop();
        slint::CloseRequestResponse::HideWindow
    });
    ui.show()?;
    runtime::start(context.borrow().state.clone());
    let timer = Timer::default();
    let weak = ui.as_weak();
    let mut previous = None;
    timer.start(TimerMode::Repeated,Duration::from_millis(40),move || {
        let Some(ui) = weak.upgrade() else { return };
        if instance.as_ref().is_some_and(|i| unsafe { WaitForSingleObject(i.1,0) == WAIT_OBJECT_0 }) {
            show(&ui);
        }
        if ui.window().is_minimized() || !ui.window().is_visible() { return; }
        let editing = context.borrow();
        let snapshot = editing.snapshot();
        if previous.as_ref() != Some(&snapshot) {
            presenter::present(&ui, &editing, &snapshot);
            previous = Some(snapshot);
        }
    });
    slint::run_event_loop()?;
    Ok(())
}

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(output::probe::MODE)) {
        output::probe::serve();
        return;
    }
    if let Err(err) = run() {
        eprintln!("Gliscor failed: {err}");
        std::process::exit(1);
    }
}
