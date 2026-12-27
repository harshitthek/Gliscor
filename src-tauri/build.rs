fn main() {
    #[cfg(all(feature = "webview", any(windows, target_os = "linux")))]
    if matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("windows" | "linux")) {
        tauri_build::build();
    }
}
