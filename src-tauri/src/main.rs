#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(all(windows, feature = "desktop"))]
use gliscor_core::gesture;
#[cfg(all(windows, feature = "desktop"))]
mod config;
#[cfg(all(windows, feature = "desktop"))]
mod desktop;
#[cfg(all(windows, feature = "desktop"))]
mod input;
#[cfg(all(windows, feature = "desktop"))]
mod lifecycle;
#[cfg(all(windows, feature = "desktop"))]
mod output;
#[cfg(all(windows, feature = "desktop"))]
mod runtime;
#[cfg(all(windows, feature = "desktop"))]
mod session;
#[cfg(all(windows, feature = "desktop"))]
mod snapshots;

#[cfg(all(windows, feature = "desktop"))]
fn main() {
    desktop::run();
}

#[cfg(all(any(target_os = "linux", target_os = "macos"), feature = "desktop"))]
mod simulated;

#[cfg(all(target_os = "linux", feature = "desktop"))]
mod touchpad;

#[cfg(all(any(target_os = "linux", target_os = "macos"), feature = "desktop"))]
fn main() {
    simulated::builder().run(tauri::generate_context!()).expect("could not start Gliscor Preview");
}

#[cfg(not(all(feature = "desktop", any(windows, target_os = "linux", target_os = "macos"))))]
fn main() -> std::process::ExitCode {
    eprintln!("Build with the desktop feature on Windows, Linux or macOS to open Gliscor.");
    std::process::ExitCode::FAILURE
}
