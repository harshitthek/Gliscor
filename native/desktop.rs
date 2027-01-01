//! The tray and gesture session outlive each settings window.
#[path = "background_check.rs"]
mod check;
pub use check::verify;

use crate::{
    background::{Kind, Mode},
    editor::Editing,
    runtime,
    wake::{Wake, Watcher},
    AppWindow, ContactWake, Desk, Tray,
};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::RefCell,
    os::windows::io::{AsRawHandle, OwnedHandle},
    path::PathBuf,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject, UI::WindowsAndMessaging::MB_ICONERROR,
};

struct Desktop {
    editing: Rc<RefCell<Editing>>,
    tray: Tray,
    window: RefCell<Option<AppWindow>>,
    visible: Arc<AtomicBool>,
    poll: Timer,
    restore: OwnedHandle,
    watcher: RefCell<Option<Watcher>>,
    preference: Option<PathBuf>,
}

impl Desktop {
    fn new(
        editing: Editing,
        restore: OwnedHandle,
        preference: Option<PathBuf>,
    ) -> Result<Rc<Self>, slint::PlatformError> {
        let desktop = Rc::new(Self {
            editing: Rc::new(RefCell::new(editing)),
            tray: Tray::new()?,
            window: RefCell::default(),
            visible: Arc::default(),
            poll: Timer::default(),
            restore,
            watcher: RefCell::default(),
            preference,
        });
        let tray = &desktop.tray;
        tray.set_shown(false);
        let weak = Rc::downgrade(&desktop);
        tray.on_restore(move || {
            if let Some(d) = weak.upgrade() {
                d.report(d.open().map_err(|e| e.to_string()));
            }
        });
        let weak = Rc::downgrade(&desktop);
        tray.on_toggle(move || {
            if let Some(d) = weak.upgrade() {
                if d.window.borrow().is_none() {
                    d.tray.invoke_restore();
                } else {
                    d.report(d.hide());
                }
            }
        });
        let weak = Rc::downgrade(&desktop);
        tray.on_sample(move || {
            if let Some(d) = weak.upgrade() {
                d.sample(false);
            }
        });
        let weak = Rc::downgrade(&desktop);
        tray.on_pause(move || {
            if let Some(d) = weak.upgrade() {
                let result = d.editing.borrow_mut().tray_pause();
                d.sample(true);
                d.report(result);
            }
        });
        let weak = Rc::downgrade(&desktop);
        tray.on_configure(move |selection| {
            let Some(d) = weak.upgrade() else { return };
            let kind = match selection {
                0 => Kind::Off,
                1 => Kind::Tray,
                2 => Kind::Keys,
                _ => return,
            };
            let mode = d.editing.borrow().background.with_kind(kind);
            d.report(d.configure(mode, true));
        });
        let weak = Rc::downgrade(&desktop);
        tray.on_customize(move || {
            if let Some(d) = weak.upgrade() {
                d.report(d.customize());
            }
        });
        let weak = Rc::downgrade(&desktop);
        tray.on_failed(move || {
            if let Some(d) = weak.upgrade() {
                d.tray.invoke_restore();
                let disabled = d.editing.borrow().background.with_kind(Kind::Off);
                d.report(d.configure(disabled, false));
                d.report(Err("The background listener stopped. Check your tray preferences.".into()));
            }
        });
        tray.on_exit_app(|| {
            let _ = slint::quit_event_loop();
        });
        Ok(desktop)
    }

    fn report(&self, result: Result<(), String>) {
        if let Err(message) = result {
            crate::notice(&message, MB_ICONERROR);
        }
    }

    fn customize(self: &Rc<Self>) -> Result<(), String> {
        self.open().map_err(|e| e.to_string())?;
        let mut editing = self.editing.borrow_mut();
        if editing.modal == "tray-keys" {
            return Ok(());
        }
        if !editing.can_unload() {
            return Err("Finish editing before changing background shortcuts.".into());
        }
        editing.modal = "tray-keys";
        let mode = editing.background;
        drop(editing);
        if let Some(ui) = self.window.borrow().as_ref() {
            ui.invoke_dismiss_picker();
            draft(ui, mode);
            ui.invoke_sample(true);
        }
        Ok(())
    }

    fn save_shortcuts(self: &Rc<Self>, ui: &AppWindow) {
        if self.editing.borrow().modal != "tray-keys" {
            return;
        }
        let desk = ui.global::<Desk>();
        let mode = Mode::from_choices(
            (desk.get_show_modifier(), desk.get_show_key()),
            (desk.get_pause_modifier(), desk.get_pause_key()),
        );
        match mode.and_then(|mode| self.configure(mode, true)) {
            Ok(()) => crate::dispatch(ui, &self.editing, "cancel", 0),
            Err(error) => desk.set_shortcut_error(error.into()),
        }
    }

    fn start_watcher(&self) -> Result<Watcher, String> {
        let restore = self.restore.try_clone().map_err(|e| e.to_string())?;
        let weak = self.tray.as_weak();
        Watcher::start(restore, move |wake| {
            let _ = weak.upgrade_in_event_loop(move |tray| match wake {
                Wake::Restore => tray.invoke_restore(),
                Wake::Toggle(id) if id == tray.get_revision() => tray.invoke_toggle(),
                Wake::Pause(id) if id == tray.get_revision() => tray.invoke_pause(),
                Wake::Failed => tray.invoke_failed(),
                _ => {}
            });
        })
        .map_err(|e| e.to_string())
    }

    fn configure(self: &Rc<Self>, mode: Mode, persist: bool) -> Result<(), String> {
        if mode.kind == Kind::Off && self.window.borrow().is_none() {
            self.open().map_err(|e| e.to_string())?;
        }
        mode.check(self.editing.borrow().snapshot().settings)?;
        let path = self.preference.clone().filter(|_| persist);
        let revision = self.tray.get_revision().wrapping_add(1);
        if mode.kind == Kind::Off {
            if let Some(path) = path {
                mode.save(&path).map_err(|e| format!("Could not save the background preference: {e}"))?;
            }
            self.watcher.take();
        } else {
            // A change to only one key must not re-register the other one.
            let mut current = self.watcher.borrow_mut();
            if let Some(worker) = current.as_ref() {
                worker.configure(mode, path, revision)?;
            } else {
                let worker = self.start_watcher()?;
                worker.configure(mode, path, revision)?;
                *current = Some(worker);
            }
        }
        let mut editing = self.editing.borrow_mut();
        editing.background = mode;
        if mode.kind == Kind::Off {
            editing.resumable = false;
        }
        self.tray.set_revision(revision);
        self.tray.set_resumable(editing.resumable);
        self.tray.set_show_chord(crate::presenter::chord(mode.pair[0]).into());
        self.tray.set_pause_chord(crate::presenter::chord(mode.pair[1]).into());
        self.tray.set_background(mode.kind as i32);
        Ok(())
    }

    fn sample(&self, force: bool) {
        if let Some(ui) = self.window.borrow().as_ref() {
            ui.invoke_sample(force);
        }
        let editing = self.editing.borrow();
        if self.tray.get_resumable() != editing.resumable {
            self.tray.set_resumable(editing.resumable);
        }
        if self.tray.get_retry_pause() != editing.retry_pause {
            self.tray.set_retry_pause(editing.retry_pause);
        }
    }

    fn open(self: &Rc<Self>) -> Result<(), slint::PlatformError> {
        if let Some(ui) = self.window.borrow().as_ref() {
            crate::show(ui);
            return Ok(());
        }
        let ui = crate::window(self.editing.clone(), false)?;
        let weak = Rc::downgrade(self);
        let window = ui.as_weak();
        ui.global::<Desk>().on_save_background(move || {
            if let (Some(d), Some(ui)) = (weak.upgrade(), window.upgrade()) {
                d.save_shortcuts(&ui);
            }
        });
        let window = ui.as_weak();
        ui.global::<Desk>().on_reset_background(move || {
            if let Some(ui) = window.upgrade() {
                draft(&ui, Mode::default());
            }
        });
        let weak = Rc::downgrade(self);
        ui.window().on_close_requested(move || {
            if let Some(d) = weak.upgrade() {
                if d.tray.get_background() != 0 {
                    // Leave the close handler before destroying the native window.
                    let weak = Rc::downgrade(&d);
                    Timer::single_shot(Duration::ZERO, move || {
                        if let Some(d) = weak.upgrade() {
                            d.report(d.hide());
                        }
                    });
                    return slint::CloseRequestResponse::KeepWindowShown;
                }
            }
            let _ = slint::quit_event_loop();
            slint::CloseRequestResponse::HideWindow
        });
        ui.show()?;
        self.window.replace(Some(ui));
        self.tray.set_unloaded(false);
        self.visible.store(true, Ordering::Release);
        let weak = Rc::downgrade(self);
        self.poll.start(TimerMode::Repeated, Duration::from_millis(40), move || {
            let Some(d) = weak.upgrade() else { return };
            if d.watcher.borrow().is_none()
                && unsafe { WaitForSingleObject(d.restore.as_raw_handle(), 0) == WAIT_OBJECT_0 }
            {
                d.tray.invoke_restore();
            }
            d.sample(false);
        });
        Ok(())
    }

    fn hide(&self) -> Result<(), String> {
        if self.watcher.borrow().is_none() {
            return Err("Enable Background mode from the tray first.".into());
        }
        if !self.editing.borrow().can_unload() {
            return Err("Finish the guide or apply or discard edits before hiding Gliscor.".into());
        }
        if let Some(ui) = self.window.borrow().as_ref() {
            ui.hide().map_err(|e| e.to_string())?;
        }
        // A destroyed Winit window need not deliver a final Focused(false).
        self.editing.borrow_mut().focused = false;
        self.visible.store(false, Ordering::Release);
        self.poll.stop();
        self.window.take();
        self.tray.set_unloaded(true);
        Ok(())
    }

    fn contact_handler(&self) -> impl FnMut(usize, Option<i32>, Option<i32>) + Send + 'static {
        let mut contact = ContactWake::default();
        let queued = Arc::new(AtomicBool::new(false));
        let visible = self.visible.clone();
        let weak = self.tray.as_weak();
        move |count, volume, brightness| {
            if !contact.observe(count, volume, brightness)
                || !visible.load(Ordering::Acquire)
                || queued.swap(true, Ordering::AcqRel)
            {
                return;
            }
            let pending = queued.clone();
            // Always sample the current window, never keep an old renderer alive.
            if weak
                .upgrade_in_event_loop(move |tray| {
                    pending.store(false, Ordering::Release);
                    tray.invoke_sample();
                })
                .is_err()
            {
                queued.store(false, Ordering::Release);
            }
        }
    }
}

pub(crate) fn draft(ui: &AppWindow, mode: Mode) {
    let desk = ui.global::<Desk>();
    desk.set_global_keys(crate::presenter::global_key_names());
    let [(show_modifier, show_key), (pause_modifier, pause_key)] = mode.choices();
    desk.set_show_modifier(show_modifier);
    desk.set_show_key(show_key);
    desk.set_pause_modifier(pause_modifier);
    desk.set_pause_key(pause_key);
    desk.set_shortcut_error(Default::default());
}

pub fn run(editing: Editing, path: PathBuf, restore: OwnedHandle) -> Result<(), Box<dyn std::error::Error>> {
    let mode = Mode::load(&path);
    let desktop = Desktop::new(editing, restore, Some(path))?;
    desktop.tray.set_shown(true);
    desktop.open()?;
    match mode {
        Ok(mode) => {
            if let Err(error) = desktop.configure(mode, false) {
                let fallback = desktop.configure(mode.with_kind(Kind::Tray), false);
                desktop.report(Err(format!("{error} Shortcuts are off. Use the tray menu.")));
                desktop.report(fallback);
            }
        }
        Err(error) => desktop.report(Err(format!("Background mode is off. {error}"))),
    }
    runtime::start(desktop.editing.borrow().state.clone(), desktop.contact_handler());
    slint::run_event_loop_until_quit()?;
    desktop.watcher.take();
    desktop.tray.set_shown(false);
    Ok(())
}
