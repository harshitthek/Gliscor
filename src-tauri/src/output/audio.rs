use super::Outcome;
use crate::lifecycle::{Event, Signals};
use std::sync::Arc;
use windows::{
    core::{implement, Result, PCWSTR},
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::*,
        System::Com::{CoCreateInstance, CLSCTX_ALL, CLSCTX_INPROC_SERVER},
    },
};

#[implement(IMMNotificationClient)]
struct Changes {
    signals: Arc<Signals>,
}

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for Changes_Impl {
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            self.signals.notify(Event::Audio);
        }
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

pub(super) struct Audio {
    devices: IMMDeviceEnumerator,
    listener: IMMNotificationClient,
}

pub(super) fn read() -> Result<(i32, bool)> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        let endpoint: Endpoints::IAudioEndpointVolume =
            devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        let value = (endpoint.GetMasterVolumeLevelScalar()? * 100.0).round() as i32;
        Ok((value, endpoint.GetMute()?.as_bool()))
    }
}

impl Audio {
    pub fn connect(signals: Arc<Signals>) -> Result<Self> {
        let listener: IMMNotificationClient = Changes { signals }.into();
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
            devices.RegisterEndpointNotificationCallback(&listener)?;
            Ok(Self { devices, listener })
        }
    }

    pub fn adjust(
        &self,
        target: impl FnOnce(i32, bool) -> Option<i32>,
        allowed: impl FnOnce() -> bool,
    ) -> Result<Outcome> {
        unsafe {
            let endpoint: Endpoints::IAudioEndpointVolume =
                self.devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
            let current = (endpoint.GetMasterVolumeLevelScalar()? * 100.0).round() as i32;
            let observed_mute = endpoint.GetMute().ok().map(|m| m.as_bool());
            let Some(next) = target(current, observed_mute.unwrap_or(false)) else {
                return Ok(Outcome::Skipped);
            };
            if next == current {
                return Ok(Outcome::Level { value: current, observed_mute });
            }
            if !allowed() {
                return Ok(Outcome::Skipped);
            }
            endpoint.SetMasterVolumeLevelScalar(next as f32 / 100.0, std::ptr::null())?;
            // Mute is a separate observation. Its failure must not invalidate
            // the reported level or turn a successful write into a retry.
            let Ok(level) = endpoint.GetMasterVolumeLevelScalar() else { return Ok(Outcome::Unverified) };
            Ok(Outcome::Level {
                value: (level * 100.0).round() as i32,
                observed_mute: endpoint.GetMute().ok().map(|m| m.as_bool()),
            })
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        unsafe {
            let _ = self.devices.UnregisterEndpointNotificationCallback(&self.listener);
        }
    }
}
