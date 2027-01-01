//! Windows HID reader for Precision Touchpad reports.
pub mod hud;
mod pointer;

use crate::{
    gesture::{Frame, Touch},
    lifecycle::{Event, Signals},
    runtime::Shared,
};
use std::{
    cell::OnceCell,
    collections::BTreeMap,
    mem::size_of,
    sync::{mpsc::SyncSender, Arc},
    time::Instant,
};
use windows::{
    core::w,
    Win32::{
        Devices::HumanInterfaceDevice::*,
        Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*},
        UI::{Input::*, WindowsAndMessaging::*},
    },
};

const DIGITIZER: u16 = 0x0d;
const PAD: u16 = 0x05;
const COUNT: u16 = 0x54;
const CONTACT_ID: u16 = 0x51;
const TIP: u16 = 0x42;
const CONFIDENT: u16 = 0x47;

#[derive(Default)]
struct Slot {
    link: u16,
    x: Option<(i32, i32)>,
    y: Option<(i32, i32)>,
}

fn position(raw: u32, axis: Option<(i32, i32)>) -> Option<f32> {
    let (lo, hi) = axis?;
    let v = i32::try_from(raw).ok()?;
    if hi <= lo || !(lo..=hi).contains(&v) {
        return None;
    }
    Some(((i64::from(v) - i64::from(lo)) as f32) / ((i64::from(hi) - i64::from(lo)) as f32))
}

#[derive(Default)]
struct Batch {
    remaining: usize,
    frame: Frame,
}

impl Batch {
    fn begin(&mut self, count: usize) -> Option<()> {
        if count > 10 {
            return None;
        }
        // Continuations have zero contact count on hybrid touchpads.
        if count > 0 || self.remaining == 0 {
            let incomplete = self.remaining > 0;
            self.frame = Frame { blocked: incomplete || count > 1, ..Frame::default() };
            self.remaining = count;
        }
        Some(())
    }

    fn finish(&mut self) -> Option<Frame> {
        (self.remaining == 0).then(|| std::mem::take(&mut self.frame))
    }

    fn accept_tip(&mut self, flags: &[u16], verify_lift: bool) -> bool {
        if !flags.contains(&TIP) {
            return false;
        }
        if verify_lift || !flags.contains(&CONFIDENT) {
            self.frame.blocked = true;
            return false;
        }
        true
    }
}

struct Device {
    handle: HANDLE,
    descriptor: Vec<u64>,
    slots: Vec<Slot>,
    report: u8,
    size: usize,
    batch: Batch,
}

fn contains(cap: &HIDP_VALUE_CAPS, usage: u16) -> bool {
    // Select the HID usage union arm indicated by IsRange.
    unsafe {
        if cap.IsRange {
            (cap.Anonymous.Range.UsageMin..=cap.Anonymous.Range.UsageMax).contains(&usage)
        } else {
            cap.Anonymous.NotRange.Usage == usage
        }
    }
}

impl Device {
    fn open(handle: HANDLE) -> Option<Self> {
        let mut bytes = 0;
        unsafe { GetRawInputDeviceInfoW(Some(handle), RIDI_PREPARSEDDATA, None, &mut bytes) };
        if !(1..=1_048_576).contains(&bytes) {
            return None;
        }
        // Keep descriptor storage aligned and alive as long as the HID parser uses it.
        let mut descriptor = vec![0u64; (bytes as usize).div_ceil(8)];
        let dest = descriptor.as_mut_ptr().cast();
        if unsafe { GetRawInputDeviceInfoW(Some(handle), RIDI_PREPARSEDDATA, Some(dest), &mut bytes) }
            == u32::MAX
        {
            return None;
        }
        let data = PHIDP_PREPARSED_DATA(descriptor.as_ptr() as isize);
        let mut caps = HIDP_CAPS::default();
        if unsafe { HidP_GetCaps(data, &mut caps) } != HIDP_STATUS_SUCCESS
            || caps.UsagePage != DIGITIZER
            || caps.Usage != PAD
        {
            return None;
        }
        let mut n = caps.NumberInputValueCaps;
        let mut fields = vec![HIDP_VALUE_CAPS::default(); n as usize];
        if n == 0
            || unsafe { HidP_GetValueCaps(HidP_Input, fields.as_mut_ptr(), &mut n, data) }
                != HIDP_STATUS_SUCCESS
        {
            return None;
        }
        fields.truncate(n as usize);
        let report = fields.iter().find(|c| c.UsagePage == DIGITIZER && contains(c, COUNT))?.ReportID;
        let mut slots = BTreeMap::<u16, Slot>::new();
        for cap in fields.iter().filter(|c| c.ReportID == report && c.UsagePage == 1) {
            let slot = slots.entry(cap.LinkCollection).or_default();
            slot.link = cap.LinkCollection;
            let range = Some((cap.LogicalMin, cap.LogicalMax));
            if contains(cap, 0x30) {
                slot.x = range;
            }
            if contains(cap, 0x31) {
                slot.y = range;
            }
        }
        let slots: Vec<_> = slots.into_values().filter(|s| s.x.is_some() && s.y.is_some()).collect();
        if slots.is_empty() {
            return None;
        }
        Some(Self {
            handle,
            descriptor,
            slots,
            report,
            size: caps.InputReportByteLength as usize,
            batch: Batch::default(),
        })
    }

    fn read(&mut self, report: &mut [u8]) -> Option<Option<Frame>> {
        if *report.first()? != self.report {
            return Some(None);
        }
        if report.len() != self.size {
            return None;
        }
        let data = PHIDP_PREPARSED_DATA(self.descriptor.as_ptr() as isize);
        let value = |page, link, usage, bytes: &[u8]| {
            let mut v = 0;
            let status =
                unsafe { HidP_GetUsageValue(HidP_Input, page, Some(link), usage, &mut v, data, bytes) };
            (status == HIDP_STATUS_SUCCESS).then_some(v)
        };
        let batch = &mut self.batch;
        batch.begin(value(DIGITIZER, 0, COUNT, report)? as usize)?;
        let mut flags = [0u16; 32];
        let mut n = flags.len() as u32;
        let buttons =
            unsafe { HidP_GetUsages(HidP_Input, 9, None, flags.as_mut_ptr(), &mut n, data, report) };
        batch.frame.blocked |= buttons == HIDP_STATUS_SUCCESS && n > 0;
        // A count of zero with no batch may be an orphaned continuation.
        // Check every slot for a tip before accepting it as a lift.
        let verify_lift = batch.remaining == 0;
        for slot in &self.slots {
            if !verify_lift && batch.remaining == 0 {
                break;
            }
            if !verify_lift {
                batch.remaining -= 1;
            }
            n = flags.len() as u32;
            let status = unsafe {
                HidP_GetUsages(
                    HidP_Input,
                    DIGITIZER,
                    Some(slot.link),
                    flags.as_mut_ptr(),
                    &mut n,
                    data,
                    report,
                )
            };
            if status != HIDP_STATUS_SUCCESS {
                return None;
            }
            let used = flags.get(..n as usize)?;
            if !batch.accept_tip(used, verify_lift) {
                continue;
            }
            batch.frame.touches.push(Touch {
                id: value(DIGITIZER, slot.link, CONTACT_ID, report)?,
                x: position(value(1, slot.link, 0x30, report)?, slot.x)?,
                y: position(value(1, slot.link, 0x31, report)?, slot.y)?,
            });
        }
        Some(batch.finish())
    }
}

// A second pad may send an idle report in the middle of a split frame.
// Keep each decoder's batch intact without accumulating old device handles.
#[derive(Default)]
struct Readers {
    current: Option<Device>,
    previous: Option<Device>,
}

impl Readers {
    fn handle(&self) -> Option<HANDLE> {
        self.current.as_ref().map(|d| d.handle)
    }

    fn select(&mut self, handle: HANDLE, state: &Shared) -> Option<&mut Device> {
        if self.handle() != Some(handle) {
            // Stop suppressing pointer movement immediately. Only a decoded
            // report can tell the runtime whether the gesture must stop.
            state.lock().unwrap().pointer_state(false, false);
            if self.previous.as_ref().is_some_and(|d| d.handle == handle) {
                std::mem::swap(&mut self.current, &mut self.previous);
            } else {
                self.previous = self.current.take();
                self.current = Device::open(handle);
            }
        }
        self.current.as_mut()
    }
}

// One Windows input message may contain several reports. Deliver every frame
// before notifying the desktop once, even when the window has been unloaded.
pub(crate) struct Frames<'a> {
    state: &'a Shared,
    wake: &'a SyncSender<()>,
    epoch: u64,
    time: u32,
}

impl Frames<'_> {
    pub(crate) fn deliver(&self, source: usize, frame: Option<Frame>) {
        let mut runtime = self.state.lock().unwrap();
        let tick = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } as u32;
        if !runtime.foreign_lift(source, frame.as_ref()) {
            runtime.input_context(tick.wrapping_sub(self.time));
        }
        if runtime.receive_touchpad(source, frame, self.epoch, self.time, tick, Instant::now()) {
            let _ = self.wake.try_send(());
        }
    }
}

pub(crate) fn dispatch_input(
    state: &Shared,
    wake: &SyncSender<()>,
    epoch: u64,
    time: u32,
    read: impl FnOnce(&Frames<'_>),
    changed: &mut impl FnMut(usize, Option<i32>, Option<i32>),
) -> (bool, bool) {
    read(&Frames { state, wake, epoch, time });
    let runtime = state.lock().unwrap();
    let view = &runtime.view;
    let candidate = runtime.pointer_candidate();
    let hold_requested = view.live && view.settings.needs_pointer_hook();
    let sample = (view.touches.len(), view.volume, view.brightness);
    drop(runtime);
    // A UI wake must never hold the gesture or output lock.
    changed(sample.0, sample.1, sample.2);
    (candidate, hold_requested)
}

fn packet(msg: &MSG, readers: &mut Readers, frames: &Frames<'_>) -> Option<()> {
    // Read the header and HID byte counts separately. RAWINPUT's mouse union can be
    // larger than a valid short HID packet, so never cast the full packet to RAWINPUT.
    let mut storage = [0u64; 2048];
    let mut size = std::mem::size_of_val(&storage) as u32;
    let header_size = size_of::<RAWINPUTHEADER>();
    let got = unsafe {
        GetRawInputData(
            HRAWINPUT(msg.lParam.0 as *mut _),
            RID_INPUT,
            Some(storage.as_mut_ptr().cast()),
            &mut size,
            header_size as u32,
        )
    };
    if got == u32::MAX || (got as usize) < header_size + 8 || got as usize > std::mem::size_of_val(&storage) {
        return None;
    }
    // SAFETY: storage is aligned and the returned byte count includes the whole header.
    let header = unsafe { storage.as_ptr().cast::<RAWINPUTHEADER>().read() };
    if header.dwType == RIM_TYPEKEYBOARD.0 {
        if (got as usize) < header_size + size_of::<RAWKEYBOARD>() {
            return None;
        }
        let key = unsafe { storage.as_ptr().cast::<u8>().add(header_size).cast::<RAWKEYBOARD>().read() };
        if matches!(key.Message, WM_KEYDOWN | WM_SYSKEYDOWN) {
            frames.state.lock().unwrap().key(key.VKey == 0x1b, msg.time);
        }
        return Some(());
    }
    if header.dwType != RIM_TYPEHID.0 {
        return Some(());
    }
    let pad = readers.select(header.hDevice, frames.state)?;
    let bytes = unsafe { std::slice::from_raw_parts_mut(storage.as_mut_ptr().cast::<u8>(), got as usize) };
    let hid = &mut bytes[header_size..];
    let length = u32::from_ne_bytes(hid[0..4].try_into().ok()?) as usize;
    let count = u32::from_ne_bytes(hid[4..8].try_into().ok()?) as usize;
    if length == 0 || count == 0 || count > (hid.len() - 8) / length {
        return None;
    }
    for report in hid[8..].chunks_exact_mut(length).take(count) {
        let frame = pad.read(report)?;
        if frame.is_none() && pad.batch.remaining == 0 {
            continue;
        }
        frames.deliver(pad.handle.0 as usize, frame);
    }
    Some(())
}

thread_local! {
    static SIGNALS: OnceCell<Arc<Signals>> = const { OnceCell::new() };
    static STATE: OnceCell<Shared> = const { OnceCell::new() };
}

fn event(message: u32, code: u32) -> Option<Event> {
    Some(match (message, code) {
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => Event::Suspend,
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL) => {
            Event::Resume
        }
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => Event::Lock,
        (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => Event::Unlock,
        (WM_WTSSESSION_CHANGE, WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT) => Event::Disconnect,
        (WM_WTSSESSION_CHANGE, WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT) => Event::Connect,
        (WM_DISPLAYCHANGE, _) => Event::Display,
        (WM_DEVICECHANGE, DBT_DEVNODES_CHANGED | DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE)
        | (WM_INPUT_DEVICE_CHANGE, _) => Event::Device,
        _ => return None,
    })
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(change) = event(msg, w.0 as u32) {
        SIGNALS.with(|s| {
            if let Some(signals) = s.get() {
                signals.notify(change);
            }
        });
        if msg == WM_POWERBROADCAST {
            return LRESULT(1);
        }
    }
    DefWindowProcW(hwnd, msg, w, l)
}

fn keyboard(hwnd: HWND, enabled: bool) -> windows::core::Result<()> {
    let raw = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: if enabled { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if enabled { hwnd } else { HWND::default() },
    };
    unsafe { RegisterRawInputDevices(&[raw], size_of::<RAWINPUTDEVICE>() as u32) }
}

struct Listener {
    hwnd: HWND,
    registered: bool,
}

impl Drop for Listener {
    fn drop(&mut self) {
        unsafe {
            if self.registered {
                let _ = WTSUnRegisterSessionNotification(self.hwnd);
            }
            let _ = KillTimer(Some(self.hwnd), 1);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub fn listen(
    state: Shared,
    wake: SyncSender<()>,
    mut changed: impl FnMut(usize, Option<i32>, Option<i32>),
) -> windows::core::Result<()> {
    let signals = state.lock().unwrap().signals.clone();
    SIGNALS.with(|s| {
        let _ = s.set(signals.clone());
    });
    STATE.with(|s| {
        let _ = s.set(state.clone());
    });
    unsafe {
        // Power and display broadcasts require a top-level window. Keep it invisible.
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: w!("Gliscor.Input.2"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.lpszClassName,
            w!("Gliscor Input"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        let target = RAWINPUTDEVICE {
            usUsagePage: DIGITIZER,
            usUsage: PAD,
            dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
            hwndTarget: hwnd,
        };
        // Session services can still be starting at sign-in. Pump messages
        // while waiting, and register no input until monitoring is active.
        let mut listener = Listener {
            hwnd,
            registered: WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_ok(),
        };
        if listener.registered {
            RegisterRawInputDevices(&[target], size_of::<RAWINPUTDEVICE>() as u32)?;
        } else {
            state.lock().unwrap().view.status = "Waiting for Windows session services";
        }
        if SetTimer(Some(hwnd), 1, if listener.registered { 50 } else { 1000 }, None) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let _focus_watch = crate::output::commands::FocusWatch::install();
        let mut hud = hud::Hud::new().ok();
        let mut hook = None;
        let mut hold_requested = false;
        let mut keys = false;
        let mut checked = None;
        let mut isolated = false;
        let mut monitoring_contact = false;
        let mut readers = Readers::default();
        let mut epoch = signals.epoch();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if !listener.registered {
                if msg.message == WM_TIMER
                    && WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_ok()
                {
                    listener.registered = true;
                    RegisterRawInputDevices(&[target], size_of::<RAWINPUTDEVICE>() as u32)?;
                    if SetTimer(Some(hwnd), 1, 50, None) == 0 {
                        return Err(windows::core::Error::from_thread());
                    }
                    state.lock().unwrap().view.status = "Waiting for touch";
                }
                DispatchMessageW(&msg);
                continue;
            }
            let current = signals.epoch();
            if current != epoch {
                epoch = current;
                readers = Readers::default();
                checked = None;
                isolated = false;
                monitoring_contact = false;
                hook = None;
                state.lock().unwrap().pointer_state(false, false);
            }
            let mut refresh = msg.message == WM_TIMER;
            if msg.message == WM_INPUT && !Signals::paused(epoch) && signals.fresh(msg.time) {
                let (candidate, requested) = dispatch_input(
                    &state,
                    &wake,
                    epoch,
                    msg.time,
                    |frames| {
                        if packet(&msg, &mut readers, frames).is_none() {
                            readers = Readers::default();
                            state.lock().unwrap().receive(Err("Unreadable touchpad report"), Instant::now());
                        }
                    },
                    &mut changed,
                );
                refresh = readers.handle() != checked
                    || (hold_requested && candidate && !monitoring_contact)
                    || requested != hold_requested;
                monitoring_contact = candidate;
            }
            if refresh {
                let (settings, live, indicator) = {
                    let mut runtime = state.lock().unwrap();
                    let now = Instant::now();
                    if msg.message == WM_TIMER {
                        runtime.input_context(0);
                        runtime.input_tick(now, msg.time);
                        monitoring_contact = runtime.pointer_candidate();
                    }
                    (runtime.gesture_settings(), runtime.view.live, runtime.indicator(now))
                };
                hold_requested = live && settings.needs_pointer_hook();
                // Plugging in a mouse need not change the touchpad handle.
                // Recheck on contact and every 50 ms during a possible hold,
                // outside the runtime lock and the low-level mouse hook.
                let handle = readers.handle();
                if handle != checked || (hold_requested && monitoring_contact) {
                    checked = handle;
                    isolated = handle.is_some_and(pointer::isolated);
                    if !isolated {
                        state.lock().unwrap().pointer_state(false, false);
                        hook = None;
                    }
                }
                if let Some(hud) = &mut hud {
                    hud.update(indicator);
                }
                let need_keys = !Signals::paused(epoch)
                    && (settings.typing_ms > 0 || hold_requested || (live && !settings.zones.is_empty()));
                if need_keys != keys {
                    if keyboard(hwnd, need_keys).is_ok() {
                        keys = need_keys;
                    } else {
                        state.lock().unwrap().view.error = Some("Keyboard activity unavailable.");
                    }
                }
                let want_hook = hold_requested && isolated && keys && handle.is_some();
                if !want_hook {
                    hook = None;
                } else if hook.is_none() {
                    hook = pointer::Hook::install(instance);
                }
                state.lock().unwrap().pointer_state(isolated, hook.is_some());
            }
            DispatchMessageW(&msg);
        }
        state.lock().unwrap().pointer_state(false, false);
        drop(hook);
        if keys {
            let _ = keyboard(hwnd, false);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_listener_delivers_batched_reports_before_notifying_an_idle_ui() {
        let state = Shared::default();
        let (wake, outputs) = std::sync::mpsc::sync_channel(1);
        let mut samples = Vec::new();
        let mut changed = |count, volume, brightness| {
            assert!(state.try_lock().is_ok(), "UI callback ran under the gesture lock");
            samples.push((count, volume, brightness));
        };
        let time = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } as u32;
        dispatch_input(
            &state,
            &wake,
            0,
            time,
            |frames| {
                for y in [0.75, 0.50, 0.25] {
                    let touch = Touch { id: 1, x: 0.02, y };
                    frames.deliver(7, Some(Frame { touches: vec![touch], blocked: false }));
                    frames.deliver(8, Some(Frame::default()));
                }
            },
            &mut changed,
        );
        dispatch_input(
            &state,
            &wake,
            0,
            time,
            |frames| frames.deliver(7, Some(Frame::default())),
            &mut changed,
        );
        assert_eq!(samples, [(1, Some(80), Some(50)), (0, Some(80), Some(50))]);
        assert_eq!(outputs.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
    }

    #[test]
    fn switching_decoders_preserves_the_swipe_and_each_pads_unfinished_batch() {
        use crate::gesture::Edge;

        let device = |handle| Device {
            handle,
            descriptor: vec![],
            slots: vec![],
            size: 0,
            report: 1,
            batch: Batch::default(),
        };
        let mut tags = [0u8; 2];
        let a = HANDLE((&raw mut tags[0]).cast());
        let b = HANDLE((&raw mut tags[1]).cast());
        let mut readers = Readers { current: Some(device(a)), previous: Some(device(b)) };
        let state = Shared::default();
        let point = |y| Frame { touches: vec![Touch { id: 1, x: 0.04, y }], blocked: false };
        let now = Instant::now();
        {
            let mut runtime = state.lock().unwrap();
            runtime.pointer_state(true, true);
            runtime.receive_touchpad(a.0 as usize, Some(point(0.75)), 0, 0, 0, now);
        }
        readers.select(b, &state).unwrap();
        {
            let mut runtime = state.lock().unwrap();
            assert!(!runtime.view.hold_available);
            runtime.receive_touchpad(b.0 as usize, Some(Frame::default()), 0, 10, 10, now);
            assert_eq!(runtime.view.edge, Some(Edge::Left));
        }
        readers.select(a, &state).unwrap();
        {
            let mut runtime = state.lock().unwrap();
            runtime.receive_touchpad(a.0 as usize, Some(point(0.25)), 0, 20, 20, now);
            assert_eq!(runtime.view.volume, Some(80));
        }
        readers.select(a, &state).unwrap().batch.begin(2).unwrap();
        assert_eq!(readers.select(b, &state).unwrap().batch.remaining, 0);
        assert_eq!(readers.select(a, &state).unwrap().batch.remaining, 2);
    }

    #[test]
    fn coordinates_are_relative_to_device_bounds() {
        assert_eq!(position(0, Some((0, 3217))), Some(0.0));
        assert_eq!(position(1959, Some((0, 1959))), Some(1.0));
        assert_eq!(position(105, Some((5, 205))), Some(0.5));
        assert_eq!(position(0, Some((0, 0))), None);
        assert_eq!(position(40, Some((0, 10))), None);
        assert_eq!(position(0, None), None);
    }

    #[test]
    fn orphaned_tip_is_not_evidence_of_lift() {
        let mut batch = Batch::default();
        batch.begin(0).unwrap();
        assert!(!batch.accept_tip(&[], true));
        assert!(!batch.accept_tip(&[TIP, CONFIDENT], true));
        assert!(batch.finish().unwrap().blocked);
        batch.begin(0).unwrap();
        assert!(!batch.accept_tip(&[CONFIDENT], true));
        assert!(!batch.finish().unwrap().blocked);
        assert!(batch.accept_tip(&[TIP, CONFIDENT], false));
    }

    #[test]
    fn delayed_and_missing_hybrid_reports() {
        let mut b = Batch::default();
        b.begin(2).unwrap();
        b.remaining -= 1;
        assert!(b.finish().is_none());
        b.begin(0).unwrap();
        b.remaining -= 1;
        assert!(b.finish().unwrap().blocked);
        b.begin(2).unwrap();
        b.begin(1).unwrap();
        b.remaining -= 1;
        assert!(b.finish().unwrap().blocked);
        assert!(b.begin(11).is_none());
    }

    #[test]
    fn an_interrupted_batch_cannot_turn_into_a_new_single_swipe() {
        let mut b = Batch::default();
        b.begin(2).unwrap();
        b.remaining -= 1;
        b.begin(1).unwrap();
        b.remaining -= 1;
        assert!(b.finish().unwrap().blocked);
        b.begin(0).unwrap();
        assert!(!b.finish().unwrap().blocked);
        b.begin(1).unwrap();
        b.remaining -= 1;
        assert!(!b.finish().unwrap().blocked);
    }

    #[test]
    fn notification_codes_are_scoped_to_their_message() {
        assert!(matches!(event(WM_POWERBROADCAST, PBT_APMSUSPEND), Some(Event::Suspend)));
        assert!(matches!(event(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC), Some(Event::Resume)));
        assert!(matches!(event(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK), Some(Event::Lock)));
        assert!(matches!(event(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK), Some(Event::Unlock)));
        assert!(matches!(event(WM_DISPLAYCHANGE, 32), Some(Event::Display)));
        for code in [DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVNODES_CHANGED] {
            assert!(matches!(event(WM_DEVICECHANGE, code), Some(Event::Device)));
            assert!(event(WM_INPUT, code).is_none());
        }
        assert!(event(WM_INPUT, WTS_SESSION_LOCK).is_none());
    }
}
