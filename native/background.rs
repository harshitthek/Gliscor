//! Slint shortcut controls and preference writes.
pub use crate::config::background::{Kind, Mode};
use crate::gesture::{zones::Shortcut, Settings};
use std::{fs, io, path::Path};

impl Mode {
    pub fn from_choices(show: (i32, i32), pause: (i32, i32)) -> Result<Self, String> {
        let chord = |(modifier, index): (i32, i32)| -> Result<Shortcut, String> {
            if !(0..=3).contains(&modifier) {
                return Err("Choose a modifier.".into());
            }
            let key = crate::editor::keys().nth(index as usize).ok_or("Choose a supported key.")?;
            Ok(Shortcut { ctrl: modifier < 2, alt: modifier >= 2, shift: modifier % 2 == 1, key })
        };
        let mode = Self { kind: Kind::Keys, pair: [chord(show)?, chord(pause)?] };
        mode.validate()?;
        Ok(mode)
    }

    pub fn choices(self) -> [(i32, i32); 2] {
        self.pair.map(|key| {
            let modifier = 2 * i32::from(key.alt) + i32::from(key.shift);
            let index = crate::editor::keys().position(|k| k == key.key).unwrap_or(0);
            (modifier, index as i32)
        })
    }

    pub fn check(self, settings: Settings) -> Result<(), String> {
        self.validate()?;
        if let Some(shortcut) = self.conflict(settings.zones) {
            return Err(format!(
                "{} is assigned to a gesture. Choose another background shortcut.",
                crate::presenter::chord(shortcut)
            ));
        }
        Ok(())
    }

    pub fn save(self, path: &Path) -> io::Result<()> {
        self.validate().map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let staging = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&staging, format!("{}\n", serde_json::to_string(&self)?))?;
        fs::rename(staging, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture::zones::Binding;

    #[test]
    fn preferences_keep_both_legacy_pairs_and_disabled_custom_keys() {
        let dir = std::env::temp_dir().join(format!("gliscor-tray-{}", std::process::id()));
        let path = dir.join("background.txt");
        assert_eq!(Mode::load(&path).unwrap(), Mode::default());
        assert!(!dir.exists());
        fs::create_dir(&dir).unwrap();
        for (text, expected) in [
            ("zp", Mode::from_choices((1, 26), (1, 16)).unwrap()),
            ("gr", Mode::from_choices((1, 7), (1, 18)).unwrap()),
            ("tray", Mode::default().with_kind(Kind::Tray)),
            ("off", Mode::default()),
        ] {
            fs::write(&path, text).unwrap();
            assert_eq!(Mode::load(&path).unwrap(), expected);
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        let custom = Mode::from_choices((0, 8), (3, 31)).unwrap();
        for kind in [Kind::Keys, Kind::Tray, Kind::Off] {
            let mode = custom.with_kind(kind);
            mode.save(&path).unwrap();
            assert_eq!(Mode::load(&path).unwrap(), mode);
            assert_eq!(mode.keys().is_some(), kind == Kind::Keys);
        }
        for invalid in ["", "0", "zp\ngr", "live", "{}", r#"{"kind":"keys","pair":[]}"#] {
            fs::write(&path, invalid).unwrap();
            assert!(Mode::load(&path).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn independent_modifiers_and_keys_round_trip_and_reject_unsafe_or_duplicate_pairs() {
        let pause = (3, 11);
        for show in [(0, 1), (1, 26), (2, 27), (3, 37), (0, 51)] {
            let mode = Mode::from_choices(show, pause).unwrap();
            assert_eq!(mode.choices(), [show, pause]);
            assert_eq!(mode.pair[1], Shortcut { ctrl: false, alt: true, shift: true, key: b'K' });
        }
        for invalid in [(-1, 1), (4, 3), (0, -1), (1, 0), (2, 44), (3, 52), (1, 53), pause] {
            assert!(Mode::from_choices(invalid, pause).is_err());
            assert!(Mode::from_choices(pause, invalid).is_err());
        }
    }

    #[test]
    fn neither_strip_can_invoke_its_own_tray_commands() {
        let mode = Mode::from_choices((0, 4), (3, 19)).unwrap();
        for shortcut in mode.pair {
            let mut settings = Settings::default();
            settings.zones.top = Binding::Shortcut { shortcut };
            assert!(mode.check(settings).is_err());
            std::mem::swap(&mut settings.zones.top, &mut settings.zones.bottom);
            assert!(mode.check(settings).is_err());
            assert!(mode.with_kind(Kind::Tray).check(settings).is_ok());
            let other = Shortcut { shift: !shortcut.shift, ..shortcut };
            settings.zones.bottom = Binding::Shortcut { shortcut: other };
            assert!(mode.check(settings).is_ok());
        }
    }
}
