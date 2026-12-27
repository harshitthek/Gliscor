use super::*;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};

// A low-level mouse hook has no device handle. Only permit it when every
// enumerated mouse collection belongs to the same HID device as the pad.
// An unknown, virtual or separate mouse keeps all movement available.
fn collection(path: &str) -> Option<(&str, &str)> {
    let mut parts = path.split('#');
    if parts.next()? != r"\\?\HID" {
        return None;
    }
    let (device, col) = parts.next()?.rsplit_once("&COL")?;
    let (instance, number) = parts.next()?.rsplit_once('&')?;
    if device.is_empty()
        || instance.is_empty()
        || col.len() != 2
        || number.len() != 4
        || !col.bytes().chain(number.bytes()).all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    Some((device, instance))
}

fn device_name(handle: HANDLE) -> Option<String> {
    let mut name = [0u16; 1024];
    let mut size = name.len() as u32;
    let length = unsafe {
        GetRawInputDeviceInfoW(Some(handle), RIDI_DEVICENAME, Some(name.as_mut_ptr().cast()), &mut size)
    };
    let name = name.get(..length as usize)?;
    Some(String::from_utf16(name).ok()?.to_ascii_uppercase())
}

pub(super) fn isolated(pad: HANDLE) -> bool {
    let Some(name) = device_name(pad) else { return false };
    let Some(identity) = collection(&name) else { return false };
    let mut devices = [RAWINPUTDEVICELIST::default(); 128];
    let mut capacity = devices.len() as u32;
    let count = unsafe {
        GetRawInputDeviceList(
            Some(devices.as_mut_ptr()),
            &mut capacity,
            size_of::<RAWINPUTDEVICELIST>() as u32,
        )
    };
    let Some(devices) = devices.get(..count as usize) else { return false };
    devices.iter().any(|d| d.hDevice == pad)
        && devices
            .iter()
            .filter(|d| d.dwType == RIM_TYPEMOUSE)
            .all(|mouse| device_name(mouse.hDevice).is_some_and(|other| collection(&other) == Some(identity)))
}

unsafe extern "system" fn movement(code: i32, event: WPARAM, data: LPARAM) -> LRESULT {
    if code == 0 && event.0 == WM_MOUSEMOVE as usize && data.0 != 0 {
        // WH_MOUSE_LL provides a live MSLLHOOKSTRUCT for HC_ACTION.
        let mouse = &*(data.0 as *const MSLLHOOKSTRUCT);
        let hold = mouse.flags & LLMHF_INJECTED == 0
            && STATE.with(|slot| {
                slot.get().and_then(|s| s.try_lock().ok()).is_some_and(|s| s.holding(Instant::now()))
            });
        if hold {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, event, data)
}

pub(super) struct Hook(HHOOK);

impl Hook {
    pub fn install(instance: HINSTANCE) -> Option<Self> {
        unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(movement), Some(instance), 0).ok().map(Self) }
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWindowsHookEx(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sibling_collections_match() {
        let pad = collection(r"\\?\HID#PAD&COL02#1&AB&0001#GUID").unwrap();
        assert_eq!(Some(pad), collection(r"\\?\HID#PAD&COL01#1&AB&0000#GUID"));
        assert_ne!(Some(pad), collection(r"\\?\HID#PAD&COL01#1&CD&0000#GUID"));
        assert_ne!(Some(pad), collection(r"\\?\HID#MOUSE&COL01#1&AB&0000#GUID"));
        for other in ["", r"\\?\ACPI#PS2#1&AB&0000#GUID", r"\\?\HID#PAD#X"] {
            assert!(collection(other).is_none());
        }
    }
}
