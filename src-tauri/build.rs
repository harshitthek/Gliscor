fn main() {
    #[cfg(all(windows, feature = "webview"))]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        tauri_build::build();
    }
}
