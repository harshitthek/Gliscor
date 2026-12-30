//! Linux Preview. Only the native picker owns device paths and only one reader can be active.
mod device;
mod evdev;
mod session;

use device::Device;
use evdev::Reader;
use gliscor_core::gesture::{Edge, Settings, Touch};
use serde::Serialize;
use session::Session;
use std::io;
use std::sync::Mutex;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Error {
    Denied,
    Unavailable,
    Unsupported,
    Disconnected,
    Session,
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::PermissionDenied => Self::Denied,
            io::ErrorKind::NotFound | io::ErrorKind::UnexpectedEof => Self::Disconnected,
            _ if error.raw_os_error() == Some(nix::libc::ENODEV) => Self::Disconnected,
            _ => Self::Unavailable,
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Serialize)]
pub(crate) struct Choice {
    token: u32,
    name: String,
}

#[derive(Serialize)]
pub(crate) struct Sample {
    touches: Vec<Touch>,
    edge: Option<Edge>,
    volume: Option<i32>,
    brightness: Option<i32>,
    feedback: Option<&'static str>,
}

struct Active {
    token: u32,
    session: Session,
    reader: Reader,
}

#[derive(Default)]
struct Picker {
    serial: u32,
    choices: Vec<(u32, Device)>,
    active: Option<Active>,
}

impl Picker {
    fn list(&mut self, devices: Vec<Device>) -> Result<Vec<Choice>> {
        self.choices.clear();
        self.active = None;
        let mut labels = Vec::new();
        for device in devices {
            if labels.iter().any(|choice: &Choice| choice.name == device.name) {
                self.choices.clear();
                return Err(Error::Unsupported);
            }
            self.serial = self.serial.checked_add(1).ok_or(Error::Unavailable)?;
            labels.push(Choice { token: self.serial, name: device.name.clone() });
            self.choices.push((self.serial, device));
        }
        Ok(labels)
    }

    fn take(&mut self, token: u32) -> Result<Device> {
        let index = self.choices.iter().position(|(id, _)| *id == token).ok_or(Error::Disconnected)?;
        let (_, device) = self.choices.swap_remove(index);
        self.choices.clear();
        Ok(device)
    }

    fn stop(&mut self, token: u32) {
        if self.active.as_ref().is_some_and(|active| active.token == token) {
            self.active = None;
        }
        self.choices.retain(|(id, _)| *id != token);
    }

    fn poll(&mut self, token: u32) -> Result<Option<Sample>> {
        let active =
            self.active.as_mut().filter(|active| active.token == token).ok_or(Error::Disconnected)?;
        active.session.guarded(|now| {
            if !active.reader.poll(now)? {
                return Ok(None);
            }
            let view = active.reader.preview().snapshot();
            Ok(Some(Sample {
                touches: view.touches.clone(),
                edge: view.edge,
                volume: view.volume,
                brightness: view.brightness,
                feedback: view.feedback,
            }))
        })
    }
}

#[derive(Default)]
pub(crate) struct Devices(Mutex<Picker>);

impl Devices {
    pub(crate) fn clear(&self) {
        let mut picker = self.0.lock().unwrap_or_else(|e| e.into_inner());
        picker.active = None;
        picker.choices.clear();
    }
}

#[tauri::command]
pub(crate) fn list_touchpads(state: tauri::State<'_, Devices>) -> Result<Vec<Choice>> {
    let mut picker = state.inner().0.lock().map_err(|_| Error::Unavailable)?;
    picker.list(device::discover()?)
}

#[tauri::command]
pub(crate) fn start_touchpad(
    window: tauri::Window,
    state: tauri::State<'_, Devices>,
    token: u32,
    settings: Settings,
) -> Result<()> {
    if !window.is_focused().unwrap_or(false) || !window.is_visible().unwrap_or(false) {
        return Err(Error::Session);
    }
    let mut picker = state.inner().0.lock().map_err(|_| Error::Unavailable)?;
    let device = picker.take(token)?;
    let mut session = Session::new()?;
    let reader = session.guarded(|_| Reader::new(device::open(&device)?, settings))?;
    picker.active = Some(Active { token, session, reader });
    Ok(())
}

#[tauri::command]
pub(crate) fn poll_touchpad(state: tauri::State<'_, Devices>, token: u32) -> Result<Option<Sample>> {
    let mut picker = state.inner().0.lock().map_err(|_| Error::Unavailable)?;
    let sample = picker.poll(token);
    if sample.is_err() {
        picker.stop(token);
    }
    sample
}

#[tauri::command]
pub(crate) fn stop_touchpad(state: tauri::State<'_, Devices>, token: u32) {
    if let Ok(mut picker) = state.inner().0.lock() {
        picker.stop(token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gliscor_core::replay;

    #[test]
    fn denied_access_and_unplug_have_distinct_errors_and_leave_replay_available() {
        assert_eq!(Error::from(io::Error::from_raw_os_error(nix::libc::EACCES)), Error::Denied);
        assert_eq!(Error::from(io::Error::from_raw_os_error(nix::libc::ENODEV)), Error::Disconnected);
        assert_eq!(replay::swipe(Edge::Left, Settings::default().left).unwrap().levels[30], 80);
    }
}
