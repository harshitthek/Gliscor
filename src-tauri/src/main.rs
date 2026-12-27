#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod gesture;
mod input;
mod lifecycle;
mod output;
mod runtime;

mod config;
mod snapshots;

use config::Config;
use gesture::{zones::Zones, Edge, Settings};
use runtime::{Runtime, Shared, Snapshot};
use std::time::Instant;
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder},
    tray::TrayIconBuilder,
    AppHandle, Manager, State,
};

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[tauri::command]
fn snapshot(state: State<'_, Shared>) -> Snapshot {
    state.lock().unwrap().snapshot(Instant::now())
}

fn preview_request(
    window: tauri::Window,
    state: State<'_, Shared>,
    file: State<'_, Config>,
    update: impl FnOnce(&mut Runtime, u64, bool) -> Result<(), &'static str>,
) -> Result<Snapshot, String> {
    let focused = window.is_focused().unwrap_or(false);
    // Never queue a start behind a slow settings write. Check the webview's
    // absolute deadline and epoch while holding the lock that commits the change.
    let _write = file.lock.try_lock().map_err(|_| "Settings are busy. Try again.")?;
    let mut guard = state.lock().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "Could not read the system clock.")?
        .as_millis() as u64;
    update(&mut guard, now, focused)?;
    Ok(guard.snapshot(Instant::now()))
}

#[tauri::command]
fn calibrate(
    side: Option<Edge>,
    epoch: u64,
    deadline: u64,
    window: tauri::Window,
    state: State<'_, Shared>,
    file: State<'_, Config>,
) -> Result<Snapshot, String> {
    preview_request(window, state, file, |guard, now, focused| {
        guard.request_calibration(side, epoch, deadline, now, focused)
    })
}

#[tauri::command]
fn preview_zones(
    options: Option<Zones>,
    epoch: u64,
    deadline: u64,
    window: tauri::Window,
    state: State<'_, Shared>,
    file: State<'_, Config>,
) -> Result<Snapshot, String> {
    preview_request(window, state, file, |guard, now, focused| {
        guard.request_zones(options, epoch, deadline, now, focused)
    })
}

#[tauri::command]
fn preview_settings(settings: Option<Settings>, state: State<'_, Shared>) -> Result<Snapshot, String> {
    let mut guard = state.lock().unwrap();
    guard.preview_settings(settings)?;
    Ok(guard.snapshot(Instant::now()))
}

fn startup(manager: &auto_launch::AutoLaunch, enable: bool) -> Result<(), String> {
    let result = if enable { manager.enable() } else { manager.disable() };
    result.map_err(|e| format!("Could not update sign-in startup: {e}"))
}

#[tauri::command]
fn save_settings(
    settings: Settings,
    recover: bool,
    program: State<'_, auto_launch::AutoLaunch>,
    state: State<'_, Shared>,
    file: State<'_, Config>,
) -> Result<Snapshot, String> {
    let mut sign_in = file.lock.lock().unwrap();
    let previous = state.lock().unwrap().view.clone();
    if previous.in_guide() {
        return Err("Close the guide before saving.".into());
    }
    if previous.recovery && !recover {
        return Err("Confirm settings recovery first.".into());
    }
    if !settings.valid() {
        return Err("Gesture settings are out of range.".into());
    }
    if !previous.can_save_zones(settings.zones) {
        return Err("Preview the new zones before applying them.".into());
    }
    if let Err(error) = sign_in.save(
        settings.startup,
        |enabled| startup(&program, enabled),
        || program.is_enabled().ok(),
        || file.save(settings, previous.live, recover && previous.recovery),
    ) {
        let mut guard = state.lock().unwrap();
        if let Some(enabled) = sign_in.enabled {
            guard.view.settings.startup = enabled;
        } else {
            guard.view.error = Some("Sign-in startup is unknown. Apply settings to retry.");
        }
        return Err(error);
    }
    let mut guard = state.lock().unwrap();
    guard.configure(settings, previous.live);
    guard.view.recovery = false;
    Ok(guard.snapshot(Instant::now()))
}

#[tauri::command]
fn set_live(live: bool, state: State<'_, Shared>, file: State<'_, Config>) -> Result<Snapshot, String> {
    let _write = file.lock.lock().unwrap();
    change_mode(&state, live, |settings, mode| file.save(settings, mode, false))
}

fn change_mode(
    state: &Shared,
    live: bool,
    save: impl FnOnce(Settings, bool) -> Result<(), String>,
) -> Result<Snapshot, String> {
    const SAVE_ERROR: &str = "Could not save the startup mode.";
    let settings = {
        let mut guard = state.lock().unwrap();
        let in_guide = guard.view.in_guide();
        if live && in_guide {
            return Err("Close the guide before switching to Live.".into());
        }
        if live && guard.view.recovery {
            return Err("Recover your settings before enabling Live.".into());
        }
        if live && guard.view.preview.is_some() {
            return Err("Apply or discard your changes before switching to Live.".into());
        }
        let settings = guard.view.settings;
        // Both guides are already paused. Keep their state and retry the
        // remembered-mode write even if an earlier pause failed to persist.
        if !live && !in_guide {
            guard.configure(settings, false);
        }
        settings
    };
    if settings.remember_live {
        if let Err(e) = save(settings, live) {
            state.lock().unwrap().view.error = Some(SAVE_ERROR);
            return Err(format!("Could not save the startup mode: {e}"));
        }
    }
    let mut guard = state.lock().unwrap();
    if guard.view.error == Some(SAVE_ERROR) {
        guard.view.error = None;
    }
    if live {
        guard.configure(settings, true);
    }
    Ok(guard.snapshot(Instant::now()))
}

#[test]
fn live_receipt_and_tray_pause_are_ordered_even_when_the_mode_switches_back() {
    let state = Shared::default();
    let initial = state.lock().unwrap().view.preview_epoch;
    let live = change_mode(&state, true, |_, _| Ok(())).unwrap();
    let paused = change_mode(&state, false, |_, _| Ok(())).unwrap();
    assert!(live.live && !paused.live);
    assert!(initial < live.preview_epoch && live.preview_epoch < paused.preview_epoch);
}

#[test]
fn zone_preview_blocks_live_and_survives_tray_pause_retries() {
    let state = Shared::default();
    let settings = Settings { remember_live: true, ..Settings::default() };
    {
        let mut guard = state.lock().unwrap();
        guard.configure(settings, false);
        let epoch = guard.view.preview_epoch;
        let options =
            Zones { top: gesture::zones::Binding::Level(gesture::Action::Volume), ..Zones::default() };
        guard.request_zones(Some(options), epoch, 1000, 0, true).unwrap();
    }
    assert!(change_mode(&state, true, |_, _| panic!("must stay in Preview")).is_err());
    assert!(change_mode(&state, false, |_, _| Err("read only".into())).is_err());
    let mut written = None;
    let view = change_mode(&state, false, |saved, live| {
        written = Some((saved, live));
        Ok(())
    })
    .unwrap();
    assert_eq!(written, Some((settings, false)));
    assert!(!view.live && view.error.is_none());
    assert_eq!(view.zones.unwrap().options.top, gesture::zones::Binding::Level(gesture::Action::Volume));
}

#[test]
fn tray_pause_retries_the_saved_mode_without_discarding_calibration() {
    let state = Shared::default();
    let saved = Settings { remember_live: true, ..Settings::default() };
    state.lock().unwrap().configure(saved, true);
    assert!(change_mode(&state, false, |_, _| Err("read only".into())).is_err());
    let draft = Settings { typing_ms: 500, ..saved };
    {
        let mut guard = state.lock().unwrap();
        assert!(!guard.view.live);
        guard.preview_settings(Some(draft)).unwrap();
        let epoch = guard.view.preview_epoch;
        guard.request_calibration(Some(Edge::Left), epoch, 1000, 0, true).unwrap();
    }
    assert!(change_mode(&state, true, |_, _| panic!("must stay in Preview")).is_err());
    assert!(change_mode(&state, false, |_, _| Err("still read only".into())).is_err());
    let mut written = None;
    let view = change_mode(&state, false, |settings, live| {
        written = Some((settings, live));
        Ok(())
    })
    .unwrap();
    assert_eq!(written, Some((saved, false)));
    assert!(!view.live && view.error.is_none());
    assert_eq!(view.preview, Some(draft));
    assert_eq!(view.calibration.unwrap().side, Edge::Left);
}

fn main() {
    // Run the isolated reader before the single-instance or UI setup.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(output::probe::MODE)) {
        output::probe::serve();
        return;
    }
    tauri::Builder::default()
        .manage(snapshots::Cache::default())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Focused(focused) = event {
                if let Some(state) = window.try_state::<Shared>() {
                    let mut guard = state.lock().unwrap();
                    if *focused {
                        guard.refresh_levels();
                    } else {
                        guard.lost_focus();
                    }
                }
            }
        })
        .setup(|app| {
            let program = config::sign_in_program().map_err(std::io::Error::other)?;
            let path = app.path().app_config_dir()?.join("settings.json");
            let file = Config::new(path);
            let state = Shared::default();
            {
                let mut guard = state.lock().unwrap();
                if let Some((settings, live)) = file.load() {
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
                        guard.configure(settings, false);
                        guard.view.error = Some("Could not check startup settings. Started in Preview.");
                    }
                }
            }
            app.manage(program);
            app.manage(file);
            app.manage(state.clone());
            let open = MenuItemBuilder::with_id("show", "Show Gliscor").build(app)?;
            let pause = MenuItemBuilder::with_id("pause", "Switch to preview").build(app)?;
            let quit = MenuItemBuilder::with_id("quit", "Quit Gliscor").build(app)?;
            let menu = MenuBuilder::new(app).items(&[&open, &pause, &quit]).build()?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().expect("Gliscor icon").clone())
                .tooltip("Gliscor")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show(app),
                    "pause" => {
                        let _ = set_live(false, app.state::<Shared>(), app.state::<Config>());
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            runtime::start(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            snapshots::poll_snapshot,
            calibrate,
            preview_zones,
            preview_settings,
            save_settings,
            set_live,
        ])
        .run(tauri::generate_context!())
        .expect("Gliscor could not start");
}
