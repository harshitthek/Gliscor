//! Discovery reads device metadata only. The webview only gets a label and a one-use choice.
use super::{Error, Result};
use nix::libc;
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};

#[derive(PartialEq, Eq)]
pub(super) struct Device {
    pub name: String,
    event: String,
    node: (u64, u64, u64),
    sys_inode: u64,
    initialized: Option<u64>,
}

fn is_touchpad(data: &str) -> bool {
    let mut pad = false;
    for line in data.lines() {
        match line {
            "E:ID_INPUT_TOUCHPAD=1" => pad = true,
            "E:ID_INPUT_KEYBOARD=1"
            | "E:ID_INPUT_TOUCHSCREEN=1"
            | "E:ID_INPUT_TABLET=1"
            | "E:ID_INPUT_MOUSE=1"
            | "E:ID_INPUT_JOYSTICK=1"
            | "E:ID_INPUT_POINTINGSTICK=1" => return false,
            _ => {}
        }
    }
    pad
}

fn identity(meta: &fs::Metadata) -> (u64, u64, u64) {
    (meta.dev(), meta.ino(), meta.rdev())
}

fn inspect(event: &str) -> Option<Device> {
    let index = event.strip_prefix("event")?.parse::<u32>().ok()?;
    if event != format!("event{index}") {
        return None;
    }
    let node = fs::symlink_metadata(format!("/dev/input/{event}")).ok()?;
    if !node.file_type().is_char_device() || libc::major(node.rdev()) != 13 {
        return None;
    }
    let sys = format!("/sys/class/input/{event}");
    let number = format!("13:{}", libc::minor(node.rdev()));
    if fs::read_to_string(format!("{sys}/dev")).ok()?.trim() != number {
        return None;
    }
    let data = fs::read_to_string(format!("/run/udev/data/c{number}")).ok()?;
    if !is_touchpad(&data) {
        return None;
    }
    let name = fs::read_to_string(format!("{sys}/device/name")).ok()?;
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return None;
    }
    Some(Device {
        event: event.to_owned(),
        name: name.chars().take(80).collect(),
        node: identity(&node),
        sys_inode: fs::metadata(sys).ok()?.ino(),
        initialized: data.lines().find_map(|line| line.strip_prefix("I:")?.parse().ok()),
    })
}

pub(super) fn discover() -> Result<Vec<Device>> {
    let entries = fs::read_dir("/sys/class/input").map_err(|_| Error::Unavailable)?;
    let mut pads: Vec<_> =
        entries.flatten().filter_map(|entry| inspect(entry.file_name().to_str()?)).collect();
    pads.sort_by(|a, b| a.event.cmp(&b.event));
    Ok(pads)
}

pub(super) fn open(device: &Device) -> Result<File> {
    // Never follow a swapped link or read events from a replacement at the same path.
    if inspect(&device.event).as_ref() != Some(device) {
        return Err(Error::Disconnected);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(format!("/dev/input/{}", device.event))
        .map_err(Error::from)?;
    if identity(&file.metadata()?) != device.node || inspect(&device.event).as_ref() != Some(device) {
        return Err(Error::Disconnected);
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::touchpad::Picker;

    fn example(name: &str, inode: u64) -> Device {
        Device {
            name: name.into(),
            event: "event7".into(),
            node: (1, inode, 13),
            sys_inode: 10,
            initialized: Some(10),
        }
    }

    #[test]
    fn tokens_expire_on_rescan_cancel_and_selection() {
        let mut picker = Picker::default();
        let old = picker.list(vec![example("Pad", 1)]).unwrap()[0].token;
        let choices = picker.list(vec![example("Pad", 2), example("Other", 3)]).unwrap();
        assert!(matches!(picker.take(old), Err(Error::Disconnected)));
        picker.stop(old);
        let token = choices[0].token;
        assert_eq!(picker.take(token).unwrap().node.1, 2);
        assert!(picker.take(token).is_err());
        assert!(picker.take(choices[1].token).is_err());
        let token = picker.list(vec![example("Pad", 1)]).unwrap()[0].token;
        picker.stop(token);
        assert!(picker.take(token).is_err());
        assert!(picker.list(vec![example("Pad", 1), example("Pad", 2)]).is_err());
        assert!(picker.choices.is_empty());
    }

    #[test]
    fn changing_the_selected_node_or_generation_changes_its_identity() {
        let choice = example("Pad", 1);
        assert!(choice == example("Pad", 1));
        assert!(choice != example("Pad", 2));
        let mut other = example("Pad", 1);
        other.initialized = Some(11);
        assert!(choice != other);
        other.initialized = Some(10);
        other.sys_inode += 1;
        assert!(choice != other);
    }

    #[test]
    fn require_a_single_touchpad_class_even_if_the_device_also_has_buttons() {
        let pad = "E:ID_INPUT_TOUCHPAD=1\nE:ID_INPUT_KEY=1";
        assert!(is_touchpad(pad));
        for bad in ["", "E:ID_INPUT_TOUCHPAD=0", "E:ID_INPUT_MOUSE=1"] {
            assert!(!is_touchpad(bad));
        }
        for kind in ["KEYBOARD", "TOUCHSCREEN", "MOUSE", "TABLET", "POINTINGSTICK", "JOYSTICK"] {
            assert!(!is_touchpad(&format!("{pad}\nE:ID_INPUT_{kind}=1")));
        }
        for name in ["event", "event-1", "event1/../event2", "/dev/input/event1"] {
            assert!(inspect(name).is_none());
        }
    }
}
