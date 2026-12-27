fn main() {
    #[cfg(all(feature = "webview", any(windows, target_os = "linux", target_os = "macos")))]
    if matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("windows" | "linux" | "macos")) {
        tauri_build::build();
    }
}
