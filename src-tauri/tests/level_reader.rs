#![cfg(all(windows, feature = "desktop"))]

use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc::channel,
    thread,
    time::Duration,
};

// Exercise the Windows GUI executable with redirected pipes. Asking for an
// event before a panel subscription exists never reads or adjusts hardware.
#[test]
fn packaged_reader_replies_without_opening_the_desktop_app() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_gliscor"))
        .arg("--gliscor-level-reader")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = channel();
    thread::spawn(move || {
        let mut line = String::new();
        if BufReader::new(output).read_line(&mut line).is_ok() {
            let _ = tx.send(line);
        }
    });
    let sent = child.stdin.as_mut().unwrap().write_all(b"W");
    let reply = rx.recv_timeout(Duration::from_secs(10));
    let _ = child.kill();
    child.wait().unwrap();
    sent.unwrap();
    assert_eq!(reply.expect("reader did not respond").trim(), r#"{"Changed":null}"#);
}
