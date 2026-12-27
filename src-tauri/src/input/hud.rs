mod meter;

use crate::gesture::Action;
use std::mem::size_of;
use windows::{
    core::{w, HSTRING},
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::*,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indicator {
    action: Action,
    result: Option<(i32, bool)>,
    pending: bool,
}

impl Indicator {
    pub fn pending(action: Action, value: i32, muted: bool) -> Self {
        Self { action, result: Some((value, muted)), pending: true }
    }

    pub fn confirmed(action: Action, result: Option<(i32, bool)>) -> Self {
        Self { action, result, pending: false }
    }

    pub fn resolve_brightness(&mut self, level: Option<i32>) {
        if self.action == Action::Brightness && self.pending {
            *self = Self::confirmed(Action::Brightness, level.map(|value| (value, false)));
        }
    }

    fn label(self) -> String {
        let name = if self.action == Action::Brightness { "Brightness" } else { "Volume" };
        let Some((value, muted)) = self.result else { return format!("{name} unavailable") };
        let mute = if muted { ", muted" } else { "" };
        let pending = if self.pending { ", pending" } else { "" };
        format!("{name} {value}%{mute}{pending}")
    }

    fn glyph(self) -> &'static str {
        match (self.action, self.result) {
            (Action::Brightness, _) => "\u{e706}",
            (_, Some((_, true))) => "\u{e74f}",
            _ => "\u{e767}",
        }
    }
}

// Keep all painting on the input thread. No webview or activation is needed.
pub(super) struct Hud {
    window: HWND,
    meter: Option<meter::Meter>,
    shown: Option<Indicator>,
}

impl Hud {
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Gliscor"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )?;
            Ok(Self { window, meter: None, shown: None })
        }
    }

    pub fn update(&mut self, next: Option<Indicator>) {
        if self.shown == next {
            return;
        }
        unsafe {
            let Some(indicator) = next else {
                let _ = ShowWindow(self.window, SW_HIDE);
                self.shown = None;
                return;
            };
            let active = GetForegroundWindow();
            let monitor = MonitorFromWindow(active, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return;
            }
            let area = info.rcWork;
            // Place our window on the destination monitor before measuring its
            // DPI. The foreground process may be unaware of display scaling.
            if (self.meter.is_none() || MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST) != monitor)
                && SetWindowPos(
                    self.window,
                    Some(HWND_TOPMOST),
                    area.left,
                    area.top,
                    1,
                    1,
                    SWP_NOACTIVATE | SWP_HIDEWINDOW,
                )
                .is_err()
            {
                return;
            }
            let dpi = (GetDpiForWindow(self.window) as i32).clamp(96, 480);
            if self.meter.as_ref().map(|m| m.dpi) != Some(dpi) {
                self.meter = meter::Meter::new(dpi);
            }
            let Some(meter) = &mut self.meter else { return };
            let position = POINT {
                x: (area.left + area.right - meter.size.cx) / 2,
                y: area.bottom - meter.size.cy - 30 * dpi / 96,
            };
            // The layered bitmap has no readable text for assistive tools.
            let _ = SetWindowTextW(self.window, &HSTRING::from(indicator.label()));
            if meter.show(self.window, position, indicator).is_ok() {
                self.shown = next;
            }
        }
    }
}

impl Drop for Hud {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

#[test]
fn accessible_labels_track_the_visible_indicator() {
    assert_eq!(Indicator::pending(Action::Volume, 0, true).label(), "Volume 0%, muted, pending");
    assert_eq!(Indicator::confirmed(Action::Volume, Some((24, true))).label(), "Volume 24%, muted");
    assert_eq!(Indicator::confirmed(Action::Brightness, Some((100, false))).label(), "Brightness 100%");
    assert_eq!(Indicator::confirmed(Action::Brightness, None).label(), "Brightness unavailable");
    assert_eq!(Indicator::confirmed(Action::Volume, None).label(), "Volume unavailable");
}
