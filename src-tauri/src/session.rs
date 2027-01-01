//! Settings and mode transactions shared by both Windows shells.
use crate::config::Config;
use crate::gesture::Settings;
use crate::runtime::{Shared, Snapshot};
use std::time::Instant;

fn startup(manager: &auto_launch::AutoLaunch, enable: bool) -> Result<(), String> {
    let result = if enable { manager.enable() } else { manager.disable() };
    result.map_err(|e| format!("Could not update sign-in startup: {e}"))
}

pub(crate) fn save_settings(
    settings: Settings,
    recover: bool,
    program: &auto_launch::AutoLaunch,
    state: &Shared,
    file: &Config,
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
    file.check_gesture_shortcuts(previous.settings.zones, settings.zones)?;
    if let Err(error) = sign_in.save(
        settings.startup,
        |enabled| startup(program, enabled),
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

pub(crate) fn change_mode(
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

#[cfg(test)]
mod tests;
