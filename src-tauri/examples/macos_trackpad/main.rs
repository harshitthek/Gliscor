//! One physical stroke per trial. Run separately from Gliscor.app.

#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod trial;

#[cfg(target_os = "macos")]
fn main() {
    app::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    panic!("The trackpad diagnostic requires macOS");
}
