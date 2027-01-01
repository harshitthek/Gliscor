//! Both Windows desktops must respect the same saved Slint shortcut assignments.
use super::Config;
use crate::gesture::zones::{Binding, Shortcut, Zones};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

pub const PATH: &str = "slint/background.txt";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Off,
    Tray,
    Keys,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Mode {
    pub kind: Kind,
    // Retain custom assignments when the user disables global shortcuts.
    pub pair: [Shortcut; 2],
}

fn ctrl_shift(key: u8) -> Shortcut {
    Shortcut { ctrl: true, alt: false, shift: true, key }
}

impl Default for Mode {
    fn default() -> Self {
        Self { kind: Kind::Off, pair: [ctrl_shift(b'Z'), ctrl_shift(b'P')] }
    }
}

impl Mode {
    pub fn with_kind(self, kind: Kind) -> Self {
        Self { kind, ..self }
    }

    pub fn keys(self) -> Option<[Shortcut; 2]> {
        (self.kind == Kind::Keys).then_some(self.pair)
    }

    pub(crate) fn validate(self) -> Result<(), String> {
        for key in self.pair {
            if key.key == 0x7b {
                return Err("Windows reserves F12. Choose a different key.".into());
            }
            if !key.valid() {
                return Err("Choose a key for each action. Alt+F4 is reserved.".into());
            }
        }
        if self.pair[0] == self.pair[1] {
            return Err("Choose different shortcuts for the two actions.".into());
        }
        Ok(())
    }

    pub fn conflict(self, zones: Zones) -> Option<Shortcut> {
        let keys = self.keys()?;
        [zones.top, zones.bottom].into_iter().find_map(|binding| match binding {
            Binding::Shortcut { shortcut } if keys.contains(&shortcut) => Some(shortcut),
            _ => None,
        })
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let text = match fs::read_to_string(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            other => other?,
        };
        let mode = match text.trim() {
            "off" => Self::default(),
            "tray" => Self::default().with_kind(Kind::Tray),
            "zp" => Self::default().with_kind(Kind::Keys),
            "gr" => Self { kind: Kind::Keys, pair: [ctrl_shift(b'G'), ctrl_shift(b'R')] },
            _ => serde_json::from_str(&text)?,
        };
        mode.validate().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(mode)
    }
}

impl Config {
    pub fn check_gesture_shortcuts(&self, previous: Zones, next: Zones) -> Result<(), String> {
        // Recovery, removal and unrelated changes must still work if the preference is unreadable.
        let assigning = [(previous.top, next.top), (previous.bottom, next.bottom)]
            .into_iter()
            .any(|(old, new)| old != new && matches!(new, Binding::Shortcut { .. }));
        if !assigning {
            return Ok(());
        }
        let mode = Mode::load(&self.path.with_file_name(PATH)).map_err(|_| {
            "Could not read Slint shortcuts. Check Background mode before assigning a shortcut."
        })?;
        if mode.conflict(next).is_some() {
            return Err(
                "That shortcut is assigned to Slint background mode. Choose another gesture shortcut.".into(),
            );
        }
        Ok(())
    }
}

#[test]
fn only_new_gesture_shortcuts_require_readable_background_preferences() {
    let base = std::env::temp_dir().join(format!("gliscor-bindings-{}", std::process::id()));
    let file = Config::new(base.join("settings.json"));
    let path = base.join(PATH);
    let empty = Zones::default();
    let assign = |key| Zones { top: Binding::Shortcut { shortcut: ctrl_shift(key) }, ..empty };
    let draft = assign(b'G');
    assert!(file.check_gesture_shortcuts(empty, draft).is_ok());
    assert!(!base.exists());
    fs::create_dir(&base).unwrap();
    fs::create_dir(base.join("slint")).unwrap();
    for text in ["", "{", "gr"] {
        fs::write(&path, text).unwrap();
        assert!(file.check_gesture_shortcuts(empty, draft).is_err());
        assert!(file.check_gesture_shortcuts(draft, draft).is_ok());
        assert!(file.check_gesture_shortcuts(draft, empty).is_ok());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
    assert!(file.check_gesture_shortcuts(empty, assign(b'X')).is_ok());
    fs::write(&path, "off").unwrap();
    assert!(file.check_gesture_shortcuts(empty, draft).is_ok());
    fs::remove_file(path).unwrap();
    fs::remove_dir(base.join("slint")).unwrap();
    fs::remove_dir(base).unwrap();
}
