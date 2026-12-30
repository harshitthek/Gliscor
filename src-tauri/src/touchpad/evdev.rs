//! Read-only Linux input ABI. Read events only after verifying the opened descriptor.
use super::{Error, Result};
use gliscor_core::gesture::Settings;
use gliscor_core::type_b::{Event, SlotState, Step, TouchpadPreview};
use nix::libc;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::mem::{size_of, size_of_val};
use std::os::fd::AsRawFd;

const SLOT: u16 = 0x2f;
const X: u16 = 0x35;
const Y: u16 = 0x36;
const TOOL: u16 = 0x37;
const ID: u16 = 0x39;
const FINGER: u16 = 0x145;
const TOUCH: u16 = 0x14a;
const EVENT_BYTES: usize = size_of::<libc::input_event>();
type Keys = [i32; 24]; // KEY_CNT = 768

// EVIOCGPROP, EVIOCGBIT, EVIOCGKEY, EVIOCGABS and EVIOCGMTSLOTS from linux/input.h.
fn query(file: &File, number: u16, words: &mut [i32]) -> Result<()> {
    let request = nix::request_code_read!(b'E', number, size_of_val(words));
    // SAFETY: Each caller uses a fixed evdev read request. Its encoded size is
    // the exact writable buffer length, including the axis word for EVIOCGMTSLOTS.
    if unsafe { libc::ioctl(file.as_raw_fd(), request as _, words.as_mut_ptr()) } < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

fn axis(file: &File, code: u16) -> Result<(i32, i32, i32)> {
    let mut info = [0; 6]; // input_absinfo
    query(file, 0x40 + code, &mut info)?;
    Ok((info[0], info[1], info[2]))
}

fn bit(words: &[i32], code: u16) -> bool {
    words[usize::from(code / 32)] & (1 << (code % 32)) != 0
}

fn control(code: u16) -> bool {
    matches!(code, 0x110..=0x117 | 0x148 | 0x14d..=0x14f)
}

fn supported(properties: i32, keys: &Keys, axes: &[i32; 2]) -> bool {
    // Require INPUT_PROP_POINTER. Reject direct, semi-MT, pointing sticks and mixed devices.
    cfg!(target_endian = "little")
        && properties & 0x6b == 1
        && [SLOT, X, Y, ID].iter().all(|&code| bit(axes, code))
        && bit(keys, FINGER)
        && bit(keys, TOUCH)
        && (0..768).all(|code| !bit(keys, code) || matches!(code, FINGER | TOUCH) || control(code))
}

pub(super) struct Reader {
    file: File,
    count: usize,
    tools: bool,
    input: Input,
}

struct Input {
    preview: TouchpadPreview,
    pressed: Keys,
    needs_query: bool,
}

impl Input {
    fn event(&mut self, kind: u16, code: u16, value: i32, now: u32) -> bool {
        let event = match (kind, code) {
            (0, 3) => Event::Dropped,
            (0, 0) => Event::Report { blocked: self.pressed.iter().any(|&word| word != 0) },
            (3, SLOT) => Event::Slot(value),
            (3, X) => Event::X(value),
            (3, Y) => Event::Y(value),
            (3, TOOL) => Event::ToolType(value),
            (3, ID) => Event::TrackingId(value),
            (1, button) if control(button) => {
                let word = &mut self.pressed[usize::from(button / 32)];
                let mask = 1 << (button % 32);
                if value == 0 {
                    *word &= !mask;
                } else {
                    *word |= mask;
                }
                return false;
            }
            _ => return false,
        };
        let step = self.preview.push(event, now);
        self.needs_query = step == Step::QueryState;
        step == Step::Refresh
    }

    fn packet(&mut self, data: &[u8], now: u32) -> Result<bool> {
        let (frames, remainder) = data.as_chunks::<EVENT_BYTES>();
        if frames.is_empty() || !remainder.is_empty() {
            return Err(Error::Disconnected);
        }
        let mut changed = false;
        for record in frames {
            // Skip the kernel timestamp. The same elapsed clock drives both ticks and reports.
            let tail = &record[EVENT_BYTES - 8..];
            let kind = u16::from_ne_bytes([tail[0], tail[1]]);
            let code = u16::from_ne_bytes([tail[2], tail[3]]);
            let value = i32::from_ne_bytes([tail[4], tail[5], tail[6], tail[7]]);
            changed |= self.event(kind, code, value, now);
        }
        Ok(changed)
    }
}

impl Reader {
    pub(super) fn new(file: File, settings: Settings) -> Result<Self> {
        let mut properties = [0; 2];
        let mut keys = [0; 24];
        let mut axes = [0; 2];
        query(&file, 0x09, &mut properties)?;
        query(&file, 0x21, &mut keys)?;
        query(&file, 0x23, &mut axes)?;
        if !supported(properties[0], &keys, &axes) {
            return Err(Error::Unsupported);
        }
        let (_, min, max) = axis(&file, SLOT)?;
        if min != 0 || !(0..32).contains(&max) {
            return Err(Error::Unsupported);
        }
        let count = max as usize + 1;
        let (_, left, right) = axis(&file, X)?;
        let (_, top, bottom) = axis(&file, Y)?;
        let preview = TouchpadPreview::new(count, (left, right), (top, bottom), settings)
            .map_err(|_| Error::Unsupported)?;
        let input = Input { preview, pressed: [0; 24], needs_query: true };
        Ok(Self { file, count, tools: bit(&axes, TOOL), input })
    }

    fn slots(&self, code: u16) -> Result<[i32; 33]> {
        let mut words = [0; 33];
        words[0] = code.into();
        query(&self.file, 0x0a, &mut words[..=self.count])?;
        Ok(words)
    }

    fn idle(&mut self, now: u32) -> Result<bool> {
        // If a finger is still down, retry on the next SYN_REPORT.
        self.input.needs_query = false;
        let ids = self.slots(ID)?;
        let xs = self.slots(X)?;
        let ys = self.slots(Y)?;
        let tools = if self.tools { self.slots(TOOL)? } else { [0; 33] };
        let mut keys = [0; 24];
        let selected = axis(&self.file, SLOT)?.0;
        query(&self.file, 0x18, &mut keys)?;
        let mut slots = [SlotState { tracking_id: -1, tool_type: 0, x: 0, y: 0 }; 32];
        for (index, slot) in slots[..self.count].iter_mut().enumerate() {
            slot.tracking_id = ids[index + 1];
            slot.tool_type = tools[index + 1];
            slot.x = xs[index + 1];
            slot.y = ys[index + 1];
        }
        // A packet arriving between ioctls invalidates the combined sample.
        let mut fd = libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: One initialized pollfd is valid for the entire zero-timeout call.
        match unsafe { libc::poll(&mut fd, 1, 0) } {
            0 => {}
            1 if fd.revents == libc::POLLIN => return Ok(false),
            _ => return Err(Error::Disconnected),
        }
        let up = keys.iter().all(|&key| key == 0);
        if !self.input.preview.confirm_idle(selected, &slots[..self.count], up, now) {
            return Ok(false);
        }
        self.input.pressed.fill(0);
        Ok(true)
    }

    pub(super) fn preview(&self) -> &TouchpadPreview {
        &self.input.preview
    }

    pub(super) fn poll(&mut self, now: u32) -> Result<bool> {
        let had_touch = !self.input.preview.snapshot().touches.is_empty();
        self.input.preview.tick(now);
        let mut changed = had_touch && self.input.preview.snapshot().touches.is_empty();
        let mut buffer = [0; EVENT_BYTES * 64];
        // Bound work per IPC call even if a device continuously supplies data.
        for _ in 0..8 {
            match self.file.read(&mut buffer) {
                Ok(n) => changed |= self.input.packet(&buffer[..n], now)?,
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    if self.input.needs_query {
                        changed |= self.idle(now)?;
                    }
                    return Ok(changed);
                }
                Err(err) => return Err(err.into()),
            }
        }
        self.input.preview.push(Event::Dropped, now);
        self.input.needs_query = false;
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
