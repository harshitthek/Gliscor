use gliscor_core::gesture::{Edge, EdgeSettings};
use gliscor_core::replay::{self, Swipe};

#[tauri::command]
fn replay_swipe(side: Edge, tuning: EdgeSettings) -> Result<Swipe, &'static str> {
    replay::swipe(side, tuning)
}

pub fn builder() -> tauri::Builder<tauri::Wry> {
    let builder =
        tauri::Builder::default().append_invoke_initialization_script("window.__GLISCOR_REPLAY__ = true;");
    #[cfg(target_os = "macos")]
    let builder = builder.invoke_handler(tauri::generate_handler![replay_swipe]);
    #[cfg(target_os = "linux")]
    let builder = {
        use crate::touchpad;
        use tauri::Manager;
        builder
            .append_invoke_initialization_script("window.__GLISCOR_TOUCHPAD__ = true;")
            .manage(touchpad::Devices::default())
            .on_window_event(|window, event| {
                if matches!(event, tauri::WindowEvent::Focused(false) | tauri::WindowEvent::Destroyed) {
                    window.state::<touchpad::Devices>().clear();
                }
            })
            .invoke_handler(tauri::generate_handler![
                replay_swipe,
                touchpad::list_touchpads,
                touchpad::start_touchpad,
                touchpad::poll_touchpad,
                touchpad::stop_touchpad,
            ])
    };
    builder
}
