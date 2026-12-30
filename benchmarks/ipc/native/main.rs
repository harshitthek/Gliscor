//! Release-only benchmark entry point. windows.ps1 builds a disposable copy of
//! the project using this file instead of the application entry point.
#![allow(dead_code)]

mod fixtures;
mod input;
mod lifecycle;
mod output;
mod runtime;
mod wire;

use gliscor_core::gesture;
use runtime::Snapshot;
use serde_json::Value;
use std::{io::Write, sync::Mutex, time::Instant};
use tauri::{
    ipc::{InvokeResponseBody, Response},
    AppHandle, State,
};
use windows::Win32::{
    Foundation::FILETIME,
    System::Threading::{GetCurrentProcess, GetProcessTimes},
};

#[derive(Default)]
struct Block {
    previous: Option<String>,
    metrics: Vec<(usize, u64)>,
}

struct Replay {
    cases: Vec<(&'static str, Vec<Snapshot>)>,
    block: Mutex<Block>,
    epoch: Instant,
}

#[tauri::command]
fn corpus(state: State<'_, Replay>) -> Vec<(&'static str, Vec<Snapshot>)> {
    state.cases.clone()
}

#[tauri::command]
fn sample(
    state: State<'_, Replay>,
    scenario: usize,
    index: usize,
    codec: String,
) -> Result<Response, String> {
    let frame =
        state.cases.get(scenario).and_then(|(_, frames)| frames.get(index)).ok_or("unknown replay frame")?;
    let mut block = state.block.lock().unwrap();
    let start = Instant::now();
    let view = frame.clone();
    let (bytes, body) = match codec.as_str() {
        "json" | "unchanged" => {
            let mut json = serde_json::to_string(&view).map_err(|e| e.to_string())?;
            if codec == "unchanged" {
                if block.previous.as_ref() == Some(&json) {
                    json = "null".into();
                } else {
                    block.previous = Some(json.clone());
                }
            }
            (json.len(), InvokeResponseBody::Json(json))
        }
        "msgpack" | "protobuf" => {
            // Projection into a dynamic value is part of the measured cost.
            let value = serde_json::to_value(&view).map_err(|e| e.to_string())?;
            let bytes = if codec == "msgpack" {
                let mut out = Vec::new();
                wire::msgpack(&mut out, &value);
                out
            } else {
                wire::protobuf(&value)
            };
            (bytes.len(), InvokeResponseBody::Raw(bytes))
        }
        _ => return Err("unknown encoding".into()),
    };
    let nanos = start.elapsed().as_nanos() as u64;
    block.metrics.push((bytes, nanos));
    Ok(Response::new(body))
}

#[tauri::command]
fn drain(state: State<'_, Replay>) -> Vec<(usize, u64)> {
    let mut block = state.block.lock().unwrap();
    std::mem::take(&mut *block).metrics
}

fn host_cpu_ms() -> windows::core::Result<f64> {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: the current-process pseudo handle needs no close. Each output
    // points at a distinct, live FILETIME for the duration of this call.
    unsafe {
        GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user)?;
    }
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Ok((ticks(kernel) + ticks(user)) as f64 / 10_000.0)
}

#[tauri::command]
fn record(state: State<'_, Replay>, mut row: Value) -> Result<(), String> {
    // Sample both clocks before writing to the pipe. PowerShell may read
    // an entire block after the WebView has already started the next one.
    if row["event"] == "start" || row["event"] == "stop" {
        let wall_ms = state.epoch.elapsed().as_secs_f64() * 1000.0;
        let cpu_ms = host_cpu_ms().map_err(|e| format!("GetProcessTimes failed: {e}"))?;
        row["host_wall_ms"] = wall_ms.into();
        row["host_cpu_ms"] = cpu_ms.into();
    }
    if row["event"] == "environment" {
        row["webview_version"] = Value::String(tauri::webview_version().expect("WebView2 version"));
    }
    println!("GLISCOR_BENCH {row}");
    std::io::stdout().flush().map_err(|e| e.to_string())
}

#[tauri::command]
fn finish(app: AppHandle, success: bool) {
    app.exit(if success { 0 } else { 1 });
}

fn main() {
    wire::check_reference();
    tauri::Builder::default()
        .manage(Replay { cases: fixtures::cases(), block: Mutex::default(), epoch: Instant::now() })
        .invoke_handler(tauri::generate_handler![corpus, sample, drain, record, finish])
        .run(tauri::generate_context!())
        .expect("benchmark WebView failed");
}
