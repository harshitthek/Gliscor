pub mod background;

use crate::gesture::{Action, EdgeSettings, Settings};
use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

pub struct Config {
    path: PathBuf,
    pub lock: Mutex<Startup>,
}

// Keep the old registry value name, but always launch the running portable
// executable, including after a rename or move. Building this is read-only.
pub fn sign_in_program() -> Result<AutoLaunch, String> {
    let path = std::env::current_exe().map_err(|err| err.to_string())?;
    AutoLaunchBuilder::new()
        .set_app_name("Glider")
        .set_app_path(path.to_str().ok_or("Invalid executable path")?)
        .build()
        .map_err(|err| err.to_string())
}

// The same lock serializes sign-in changes, settings replacement and tray pause.
#[derive(Default)]
pub struct Startup {
    pub enabled: Option<bool>,
}

impl Startup {
    pub fn save(
        &mut self,
        requested: bool,
        update: impl Fn(bool) -> Result<(), String>,
        inspect: impl FnOnce() -> Option<bool>,
        persist: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        if self.enabled == Some(requested) {
            return persist();
        }
        let previous = self.enabled;
        update(requested)?;
        self.enabled = Some(requested);
        if let Err(error) = persist() {
            let Some(prior) = previous else {
                return Err(format!(
                    "{error} The sign-in change was applied, but the old state was unknown."
                ));
            };
            if let Err(rollback) = update(prior) {
                self.enabled = inspect();
                return Err(format!("{error} Could not restore sign-in startup. {rollback}"));
            }
            self.enabled = Some(prior);
            return Err(error);
        }
        Ok(())
    }
}

fn create_backup(
    path: &Path,
    original: &[u8],
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<(), String> {
    match fs::File::create_new(path) {
        Ok(mut file) => {
            if let Err(error) = write(&mut file) {
                drop(file);
                if let Err(cleanup) = fs::remove_file(path) {
                    return Err(format!(
                        "Could not back up settings: {error}. Could not remove partial backup: {cleanup}"
                    ));
                }
                return Err(format!("Could not back up settings: {error}"));
            }
        }
        // A previous attempt may have backed up this file but failed to replace it.
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            if fs::read(path).ok().as_deref() != Some(original) {
                return Err("Move the previous settings.json.backup before recovery.".into());
            }
        }
        Err(e) => return Err(format!("Could not back up settings: {e}")),
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record<T> {
    version: u8,
    settings: T,
    live: bool,
}

// Both old formats had exactly one tuning. A flat v0.1 file had only the
// first five fields. Version 2 added the Windows preferences and a wrapper.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SharedSettings {
    left: Action,
    right: Action,
    width: u8,
    sensitivity: u8,
    reverse: bool,
    #[serde(default)]
    startup: bool,
    #[serde(default)]
    remember_live: bool,
    #[serde(default = "indicator_default")]
    indicator: bool,
    #[serde(default)]
    typing_ms: u16,
    #[serde(default)]
    hold: bool,
}

fn indicator_default() -> bool {
    true
}

impl From<SharedSettings> for Settings {
    fn from(old: SharedSettings) -> Self {
        let side = |action| EdgeSettings {
            action,
            width: old.width,
            sensitivity: old.sensitivity,
            reverse: old.reverse,
        };
        Self {
            left: side(old.left),
            right: side(old.right),
            linked: true,
            zones: Default::default(),
            startup: old.startup,
            remember_live: old.remember_live,
            indicator: old.indicator,
            typing_ms: old.typing_ms,
            hold: old.hold,
            cursor: Default::default(),
        }
    }
}

fn decode(bytes: &[u8]) -> Option<(Settings, bool)> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object()?;
    // Deserialize the original bytes so duplicate fields are rejected too.
    let (settings, live) = match object.get("version") {
        None if object.len() == 5 => {
            let old = serde_json::from_slice::<SharedSettings>(bytes).ok()?;
            (Settings::from(old), false)
        }
        Some(version) if version.as_u64() == Some(2) && value["settings"].is_object() => {
            let record = serde_json::from_slice::<Record<SharedSettings>>(bytes).ok()?;
            (Settings::from(record.settings), record.live)
        }
        Some(version)
            if matches!(version.as_u64(), Some(3..=5))
                && value["settings"].is_object()
                && value["settings"]["left"].is_object()
                && value["settings"]["right"].is_object() =>
        {
            let format = if value["settings"].get("cursor").is_some() {
                5
            } else if value["settings"].get("zones").is_some() {
                4
            } else {
                3
            };
            if version.as_u64() != Some(format) {
                return None;
            }
            let record = serde_json::from_slice::<Record<Settings>>(bytes).ok()?;
            (record.settings, record.live)
        }
        _ => return None,
    };
    settings.valid().then_some((settings, settings.remember_live && live))
}

impl Config {
    pub fn new(path: PathBuf) -> Self {
        Self { path, lock: Mutex::default() }
    }

    pub fn load(&self) -> Option<(Settings, bool)> {
        match fs::read(&self.path) {
            Ok(bytes) => decode(&bytes),
            Err(e) if e.kind() == ErrorKind::NotFound => Some((Settings::default(), false)),
            Err(_) => None,
        }
    }

    pub fn save(&self, settings: Settings, live: bool, recover: bool) -> Result<(), String> {
        if !settings.valid() {
            return Err("Gesture settings are out of range.".into());
        }
        let prior = self.load();
        if prior.is_none() && !recover {
            return Err("Settings changed on disk. Restart Gliscor to review them.".into());
        }
        let version = if !settings.cursor.is_default() {
            5
        } else if settings.zones.is_empty() {
            3
        } else {
            4
        };
        let record = Record { version, settings, live: settings.remember_live && live };
        let bytes = serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?;
        let path = &self.path;
        let parent = path.parent().ok_or("Cannot locate the settings directory.")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        if prior.is_none() {
            let backup = path.with_extension("json.backup");
            let original = fs::read(path).map_err(|e| format!("Could not read settings: {e}"))?;
            create_backup(&backup, &original, |file| file.write_all(&original))?;
        }
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temporary, bytes).map_err(|e| e.to_string())?;
        fs::rename(&temporary, path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_uses_the_running_executable_and_the_original_entry() {
        let program = sign_in_program().unwrap();
        assert_eq!(program.get_app_name(), "Glider");
        assert_eq!(Path::new(program.get_app_path()), std::env::current_exe().unwrap());
        assert!(program.get_args().is_empty());
    }

    #[test]
    fn applying_sign_in_off_then_on_performs_both_updates() {
        let mut startup = Startup { enabled: Some(true) };
        let updates = std::cell::RefCell::new(Vec::new());
        for requested in [false, true] {
            startup
                .save(
                    requested,
                    |enabled| {
                        updates.borrow_mut().push(enabled);
                        Ok(())
                    },
                    || panic!("no rollback expected"),
                    || Ok(()),
                )
                .unwrap();
            assert_eq!(startup.enabled, Some(requested));
        }
        assert_eq!(updates.into_inner(), [false, true]);
    }

    #[test]
    fn rollback_failure_rechecks_startup_and_retries_if_unknown() {
        for actual in [Some(true), Some(false), None] {
            let mut startup = Startup { enabled: Some(false) };
            let error = startup
                .save(
                    true,
                    |on| {
                        if on {
                            Ok(())
                        } else {
                            Err("denied".into())
                        }
                    },
                    || actual,
                    || Err("disk full".into()),
                )
                .unwrap_err();
            assert!(error.contains("disk full") && error.contains("denied"));
            assert_eq!(startup.enabled, actual);
            let called = std::cell::Cell::new(false);
            startup
                .save(
                    false,
                    |on| {
                        assert!(!on);
                        called.set(true);
                        Ok(())
                    },
                    || panic!("no rollback expected"),
                    || Ok(()),
                )
                .unwrap();
            assert_eq!(called.get(), actual != Some(false));
            assert_eq!(startup.enabled, Some(false));
        }
    }

    #[test]
    fn partial_backup_is_removed_and_a_completed_backup_is_never_overwritten() {
        let path = std::env::temp_dir().join(format!("gliscor-partial-{}.backup", std::process::id()));
        let error = create_backup(&path, b"original", |file| {
            file.write_all(b"orig")?;
            Err(io::Error::other("disk full"))
        })
        .unwrap_err();
        assert!(error.contains("disk full"));
        assert!(!path.exists());
        create_backup(&path, b"original", |file| file.write_all(b"original")).unwrap();
        assert!(create_backup(&path, b"other", |_| panic!("must not write")).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn recovery_retries_only_against_the_same_backup() {
        let root = std::env::temp_dir().join(format!("gliscor-recovery-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let config = Config::new(root.join("settings.json"));
        let backup = root.join("settings.json.backup");
        let temp = root.join(format!("settings.{}.tmp", std::process::id()));
        fs::write(&config.path, b"unreadable").unwrap();
        assert!(config.load().is_none());
        assert!(!backup.exists());
        assert!(config.save(Settings::default(), false, false).is_err());
        fs::create_dir(&temp).unwrap();
        assert!(config.save(Settings::default(), false, true).is_err());
        fs::remove_dir(&temp).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), b"unreadable");
        fs::write(&config.path, b"different").unwrap();
        assert!(config.save(Settings::default(), false, true).is_err());
        assert_eq!(fs::read(&config.path).unwrap(), b"different");
        fs::write(&config.path, b"unreadable").unwrap();
        config.save(Settings::default(), true, true).unwrap();
        assert_eq!(config.load(), Some((Settings::default(), false)));
        assert_eq!(fs::read(&backup).unwrap(), b"unreadable");
        fs::remove_file(backup).unwrap();
        fs::remove_file(&config.path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn migration_never_opts_into_startup_or_live() {
        let old = br#"{"left":"off","right":"volume","width":9,"sensitivity":5,"reverse":true}"#;
        let (s, live) = decode(old).unwrap();
        assert!(!live && !s.remember_live && !s.startup && !s.hold);
        assert_eq!(s.left, EdgeSettings { action: Action::Off, width: 9, sensitivity: 5, reverse: true });
        assert_eq!(s.right, EdgeSettings { action: Action::Volume, ..s.left });
        assert!(s.linked);
        assert_eq!(s.typing_ms, 0);
        assert!(s.indicator);
        for raw in ["", "null", "{}", "[]", "invalid"] {
            assert!(decode(raw.as_bytes()).is_none());
        }
    }

    #[test]
    fn upgrading_shared_settings_is_read_only_until_explicit_save() {
        let root = std::env::temp_dir().join(format!("gliscor-migration-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let config = Config::new(root.join("settings.json"));
        assert_eq!(config.load(), Some((Settings::default(), false)));
        assert!(!config.path.exists());
        let flat = r#"{"left":"off","right":"off","width":6,"sensitivity":1,"reverse":true}"#;
        let v2 = r#"{"version":2,"live":true,"settings":{
            "left":"brightness","right":"brightness","width":22,"sensitivity":5,"reverse":true,
            "indicator":false,"remember_live":true,"hold":true,"startup":true,"typing_ms":700}}"#;
        for (text, action, width, speed, remembered) in
            [(flat, Action::Off, 6, 1, false), (v2, Action::Brightness, 22, 5, true)]
        {
            fs::write(&config.path, text).unwrap();
            let (mut settings, live) = config.load().unwrap();
            assert_eq!(settings.left, EdgeSettings { action, width, sensitivity: speed, reverse: true });
            assert_eq!(settings.left, settings.right);
            assert!(settings.linked);
            assert_eq!(live, remembered);
            assert_eq!(settings.indicator, !remembered);
            assert_eq!(settings.startup, remembered);
            assert_eq!(settings.hold, remembered);
            assert_eq!(settings.typing_ms, if remembered { 700 } else { 0 });
            assert_eq!(fs::read(&config.path).unwrap(), text.as_bytes());
            assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
            settings.linked = false;
            settings.left.width = 11;
            config.save(settings, live, false).unwrap();
            let saved = fs::read(&config.path).unwrap();
            assert_eq!(serde_json::from_slice::<Record<Settings>>(&saved).unwrap().version, 3);
            assert_eq!(config.load(), Some((settings, live)));
            assert_eq!(fs::read(&config.path).unwrap(), saved);
        }
        fs::remove_file(config.path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn only_custom_cursor_rules_require_version_five() {
        let root = std::env::temp_dir().join(format!("gliscor-cursor-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let config = Config::new(root.join("settings.json"));
        let mut settings = Settings { hold: true, remember_live: true, ..Settings::default() };
        for (lower, version) in [(Action::Off, 3), (Action::Volume, 4)] {
            settings.zones.lower_right = lower;
            settings.cursor.left.travel = 0;
            settings.cursor.right.travel = 20;
            settings.cursor.right.delay_ms = 500;
            settings.cursor.horizontal = false;
            for expected in [5, version] {
                config.save(settings, true, false).unwrap();
                let saved = fs::read(&config.path).unwrap();
                let record: serde_json::Value = serde_json::from_slice(&saved).unwrap();
                assert_eq!(record["version"], expected);
                assert_eq!(record["settings"].get("cursor").is_some(), expected == 5);
                assert_eq!(config.load(), Some((settings, true)));
                assert_eq!(fs::read(&config.path).unwrap(), saved);
                settings.cursor = Default::default();
            }
        }
        fs::remove_file(config.path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn invalid_cursor_rules_never_restore_live() {
        let mut settings = Settings { hold: true, remember_live: true, ..Settings::default() };
        settings.cursor.right.enabled = false;
        let source = serde_json::to_value(Record { version: 5, settings, live: true }).unwrap();
        let load = |value: &serde_json::Value| decode(&serde_json::to_vec(value).unwrap());
        assert_eq!(load(&source), Some((settings, true)));
        for side in ["left", "right"] {
            for (field, invalid) in
                [("travel", 21), ("travel", -1), ("delay_ms", 1), ("delay_ms", 525), ("unknown", 0)]
            {
                let mut value = source.clone();
                value["settings"]["cursor"][side][field] = invalid.into();
                assert!(load(&value).is_none(), "{value}");
            }
            let mut value = source.clone();
            value["settings"]["cursor"][side].as_object_mut().unwrap().remove("enabled");
            assert!(load(&value).is_none());
        }
        for version in [3, 4] {
            let mut value = source.clone();
            value["version"] = version.into();
            assert!(load(&value).is_none());
        }
        let mut value = source;
        value["settings"]["cursor"] = serde_json::Value::Null;
        assert!(load(&value).is_none());
        value["settings"].as_object_mut().unwrap().remove("cursor");
        assert!(load(&value).is_none());
    }

    #[test]
    fn zone_settings_round_trip_and_reject_incomplete_or_unsupported_shortcuts() {
        use crate::gesture::zones::{Binding, Media, Shortcut, Zones};
        let shortcut = Shortcut { ctrl: true, shift: false, alt: false, key: b'K' };
        let zones = Zones {
            top: Binding::Shortcut { shortcut },
            bottom: Binding::Media(Media::Seek),
            ..Zones::default()
        };
        let settings = Settings { zones, remember_live: true, ..Settings::default() };
        let record = Record { version: 4, settings, live: true };
        let bytes = serde_json::to_vec(&record).unwrap();
        assert_eq!(decode(&bytes), Some((settings, true)));
        let mut value = serde_json::to_value(record).unwrap();
        value["version"] = 3.into();
        assert!(decode(&serde_json::to_vec(&value).unwrap()).is_none());
        value["version"] = 4.into();
        for invalid in [
            serde_json::Value::Null,
            serde_json::json!({}),
            serde_json::json!(""),
            serde_json::json!({"key":75,"ctrl":true}),
            serde_json::json!(Shortcut { key: 0, ..shortcut }),
            serde_json::json!(Shortcut { ctrl: false, ..shortcut }),
            serde_json::json!(Shortcut { alt: true, ..shortcut }),
            serde_json::json!(Shortcut { ctrl: false, alt: true, key: 0x73, ..shortcut }),
        ] {
            value["settings"]["zones"]["top"]["shortcut"] = invalid;
            assert!(decode(&serde_json::to_vec(&value).unwrap()).is_none());
        }
    }

    #[test]
    fn truncated_or_corrupt_settings_never_restore_live() {
        use crate::gesture::zones::{Binding, Media, Zones};
        for (version, zones) in
            [(3, Zones::default()), (4, Zones { top: Binding::Media(Media::Mute), ..Zones::default() })]
        {
            let settings = Settings { remember_live: true, zones, ..Settings::default() };
            let mut bytes = serde_json::to_vec(&Record { version, settings, live: true }).unwrap();
            assert_eq!(decode(&bytes), Some((settings, true)));
            // Exercise every possible interrupted write, including an empty file.
            for i in 0..bytes.len() {
                assert!(decode(&bytes[..i]).is_none(), "v{version} truncated at {i}");
                let old = std::mem::replace(&mut bytes[i], 0xff);
                assert!(decode(&bytes).is_none(), "v{version} invalid byte at {i}");
                bytes[i] = old;
            }
        }
    }

    #[test]
    fn saved_shortcuts_accept_only_supported_keys_and_modifier_combinations() {
        use crate::gesture::zones::{Binding, Shortcut, Zones};
        for key in u8::MIN..=u8::MAX {
            let supported = key.is_ascii_uppercase()
                || key.is_ascii_digit()
                || (37..=40).contains(&key)
                || (112..=123).contains(&key);
            for mask in 0..8 {
                let shortcut =
                    Shortcut { ctrl: mask & 1 != 0, alt: mask & 2 != 0, shift: mask & 4 != 0, key };
                let binding = Binding::Shortcut { shortcut };
                let expected = supported
                    && match mask {
                        1 | 5 => true,       // Ctrl, with or without Shift
                        2 | 6 => key != 115, // Alt, except Alt+F4
                        _ => false,
                    };
                for zones in [
                    Zones { top: binding, ..Zones::default() },
                    Zones { bottom: binding, ..Zones::default() },
                ] {
                    let settings = Settings { zones, ..Settings::default() };
                    assert_eq!(settings.valid(), expected, "{zones:?}");
                }
            }
        }
    }

    #[test]
    fn reject_bad_versions_missing_or_invalid_edges_and_inconsistent_links() {
        let record = Record { version: 3, settings: Settings::default(), live: true };
        let source = serde_json::to_value(record).unwrap();
        let rejected = |value: serde_json::Value| {
            assert!(decode(&serde_json::to_vec(&value).unwrap()).is_none(), "{value}");
        };
        for version in [0, 1, 2, 4, 255] {
            let mut value = source.clone();
            value["version"] = version.into();
            rejected(value);
        }
        for side in ["left", "right"] {
            for field in ["action", "width", "sensitivity", "reverse"] {
                let mut value = source.clone();
                value["settings"][side].as_object_mut().unwrap().remove(field);
                rejected(value);
            }
            for (field, bad) in [("width", 5), ("width", 23), ("sensitivity", 0), ("sensitivity", 6)] {
                let mut value = source.clone();
                value["settings"][side][field] = bad.into();
                rejected(value);
            }
            let mut value = source.clone();
            value["settings"][side] = serde_json::Value::Null;
            rejected(value);
            let mut value = source.clone();
            value["settings"]["linked"] = true.into();
            value["settings"][side]["width"] = 8.into();
            rejected(value);
        }
        for field in ["linked", "left", "right", "remember_live", "startup", "typing_ms", "hold", "indicator"]
        {
            let mut value = source.clone();
            value["settings"].as_object_mut().unwrap().remove(field);
            rejected(value);
        }
    }

    #[test]
    fn restore_requires_explicit_preference_valid_data_and_a_saved_live_session() {
        for remember_live in [false, true] {
            for live in [false, true] {
                for startup in [false, true] {
                    let settings = Settings { remember_live, startup, ..Settings::default() };
                    let mut record = Record { version: 3, settings, live };
                    let bytes = serde_json::to_vec(&record).unwrap();
                    assert_eq!(decode(&bytes), Some((settings, remember_live && live)));
                    record.version = 4;
                    assert!(decode(&serde_json::to_vec(&record).unwrap()).is_none());
                }
            }
        }
        assert!(Settings { typing_ms: 1500, ..Settings::default() }.valid());
        assert!(!Settings { typing_ms: 1501, ..Settings::default() }.valid());
    }
}
