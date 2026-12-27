#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(all(windows, feature = "desktop"))]
use gliscor::gesture;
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
mod snapshots;

#[cfg(all(windows, feature = "desktop"))]
fn main() {
    desktop::run();
}

#[cfg(all(target_os = "linux", feature = "desktop"))]
mod linux;

#[cfg(all(target_os = "linux", feature = "desktop"))]
fn main() {
    linux::run();
}

#[cfg(not(all(feature = "desktop", any(windows, target_os = "linux"))))]
fn main() -> std::process::ExitCode {
    eprintln!("Build with the desktop feature on Windows or Linux to open Gliscor.");
    std::process::ExitCode::FAILURE
}
