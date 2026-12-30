#![cfg(windows)]

#[path = "../../src-tauri/tests/common/reader.rs"]
mod reader;

#[test]
fn packaged_reader_replies_without_opening_the_desktop_app() {
    reader::check(env!("CARGO_BIN_EXE_gliscor-slint"));
}
