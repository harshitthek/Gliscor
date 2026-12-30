use crate::config::{self, Config};
use crate::runtime::{self, Runtime, Shared, Snapshot};
use crate::session::{self, change_mode};
use crate::{output, snapshots};
use gliscor_core::gesture::{zones::Zones, Edge, Settings};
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

// WebView2 can hold keyboard focus in a child while the top-level window
// reports false. Require this exact foreground window, even within our process.
fn preview_has_focus(handle: Option<usize>, foreground: Option<output::commands::Destination>) -> bool {
    foreground.is_some_and(|target| {
        target.window != 0 && Some(target.window) == handle && target.process == std::process::id()
    })
}

fn preview_request(
    window: tauri::Window,
    state: State<'_, Shared>,
    file: State<'_, Config>,
    update: impl FnOnce(&mut Runtime, u64, bool) -> Result<(), &'static str>,
) -> Result<Snapshot, String> {
    let handle = window.hwnd().ok().map(|hwnd| hwnd.0 as usize);
    // Never queue a start behind a slow settings write. Check the webview's
    // absolute deadline and epoch while holding the lock that commits the change.
    let _write = file.lock.try_lock().map_err(|_| "Settings are busy. Try again.")?;
    let mut guard = state.lock().unwrap();
    let focused = preview_has_focus(handle, output::commands::foreground());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "Could not read the system clock.")?
        .as_millis() as u64;
    update(&mut guard, now, focused)?;
    Ok(guard.snapshot(Instant::now()))
}

#[test]
fn preview_requires_the_same_foreground_window_and_process() {
    use output::commands::Destination;

    let active = Destination { window: 42, process: std::process::id(), generation: 1 };
    assert!(preview_has_focus(Some(42), Some(active)));
    assert!(!preview_has_focus(Some(43), Some(active)));
    assert!(!preview_has_focus(None, Some(active)));
    assert!(!preview_has_focus(Some(42), None));
    assert!(!preview_has_focus(None, None));
    assert!(!preview_has_focus(Some(0), Some(Destination { window: 0, ..active })));
    assert!(!preview_has_focus(Some(42), Some(Destination { process: 0, ..active })));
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

#[tauri::command]
fn save_settings(
    settings: Settings,
    recover: bool,
    program: State<'_, auto_launch::AutoLaunch>,
    state: State<'_, Shared>,
    file: State<'_, Config>,
) -> Result<Snapshot, String> {
    session::save_settings(settings, recover, &program, &state, &file)
}

#[tauri::command]
fn set_live(live: bool, state: State<'_, Shared>, file: State<'_, Config>) -> Result<Snapshot, String> {
    let _write = file.lock.lock().unwrap();
    change_mode(&state, live, |settings, mode| file.save(settings, mode, false))
}

pub(super) fn run() {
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
            runtime::start(state, |_, _, _| {});
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshots::snapshot,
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
