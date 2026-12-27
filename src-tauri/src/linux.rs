use gliscor::gesture::{Edge, EdgeSettings};
use gliscor::replay::{self, Swipe};

#[tauri::command]
fn replay_swipe(side: Edge, tuning: EdgeSettings) -> Result<Swipe, &'static str> {
    replay::swipe(side, tuning)
}

pub fn run() {
    tauri::Builder::default()
        .append_invoke_initialization_script("window.__GLISCOR_REPLAY__ = true;")
        .invoke_handler(tauri::generate_handler![replay_swipe])
        .run(tauri::generate_context!())
        .expect("could not start Gliscor Preview");
}
