//! What Paseo's desktop app keeps for itself, apart from the other choices.

use serde_json::{Map, Value, json};

use crate::kept::Write;

/// Where the choices are kept.
pub const DESKTOP_SETTINGS: &str = "desktop-settings";

/// The choices, with everything that is kept beside them.
#[derive(Debug, Clone, PartialEq)]
pub struct Desktop {
    manages_daemon: bool,
    keeps_daemon: bool,
    plays_sound: bool,
    raw: Map<String, Value>,
}

impl Desktop {
    /// Reads what is kept. Whatever is missing or no good is as if nobody chose.
    pub fn read(text: Option<&str>) -> Self {
        let raw = text.and_then(|text| serde_json::from_str::<Value>(text).ok());
        let raw = match raw {
            Some(Value::Object(raw)) => raw,
            _ => Map::new(),
        };
        let own = |part: &str, name: &str| {
            raw.get("settings")
                .and_then(|own| own[part][name].as_bool())
        };
        Self {
            manages_daemon: own("daemon", MANAGES).unwrap_or(true),
            keeps_daemon: own("daemon", KEEPS).unwrap_or(false),
            plays_sound: own("notifications", SOUND).unwrap_or(true),
            raw,
        }
    }

    /// Whether the app starts and stops a daemon of its own.
    pub const fn manages_daemon(&self) -> bool {
        self.manages_daemon
    }

    /// Whether that daemon goes on when the app quits.
    pub const fn keeps_daemon(&self) -> bool {
        self.keeps_daemon
    }

    /// What it gives back has to be written.
    pub fn manage_daemon(&mut self, manages: bool) -> Write {
        self.manages_daemon = manages;
        self.keep("daemon", MANAGES, manages)
    }

    /// What it gives back has to be written.
    pub fn keep_daemon(&mut self, keeps: bool) -> Write {
        self.keeps_daemon = keeps;
        self.keep("daemon", KEEPS, keeps)
    }

    /// Whether the system plays a sound with a notice.
    pub const fn plays_sound(&self) -> bool {
        self.plays_sound
    }

    /// What it gives back has to be written.
    pub fn play_sound(&mut self, plays_sound: bool) -> Write {
        self.plays_sound = plays_sound;
        self.keep("notifications", SOUND, plays_sound)
    }

    fn keep(&mut self, part: &str, name: &str, value: bool) -> Write {
        self.raw.insert("version".into(), 1.into());
        let settings = object(self.raw.entry("settings").or_insert(Value::Null));
        let own = object(settings.entry(part).or_insert(Value::Null));
        own.insert(name.into(), value.into());
        Write {
            name: DESKTOP_SETTINGS,
            text: Value::Object(self.raw.clone()).to_string(),
        }
    }
}

const MANAGES: &str = "manageBuiltInDaemon";
const KEEPS: &str = "keepRunningAfterQuit";
const SOUND: &str = "playSound";

/// The object in `value`, which becomes an empty one if it is something else.
fn object(value: &mut Value) -> &mut Map<String, Value> {
    if !value.is_object() {
        *value = json!({});
    }
    value.as_object_mut().expect("it is one")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_has_a_daemon_that_ends_with_it_until_somebody_chooses() {
        let odd = r#"{"settings":{"daemon":{"manageBuiltInDaemon":0,"keepRunningAfterQuit":"y"}}}"#;
        for text in [None, Some("{"), Some("[]"), Some("{}"), Some(odd)] {
            let own = Desktop::read(text);
            assert_eq!((own.manages_daemon(), own.keeps_daemon()), (true, false));
        }
        let mut own = Desktop::read(None);
        own.manage_daemon(false);
        let written = own.keep_daemon(true);
        assert_eq!(written.name, DESKTOP_SETTINGS);
        let own = Desktop::read(Some(&written.text));
        assert_eq!((own.manages_daemon(), own.keeps_daemon()), (false, true));
    }

    #[test]
    fn the_sound_is_on_until_somebody_turns_it_off() {
        for text in [None, Some("{"), Some("[]"), Some("{}")] {
            assert!(Desktop::read(text).plays_sound());
        }
        let odd = r#"{"settings":{"notifications":{"playSound":"no"}}}"#;
        assert!(Desktop::read(Some(odd)).plays_sound());
        let mut own = Desktop::read(None);
        let written = own.play_sound(false);
        assert_eq!(written.name, DESKTOP_SETTINGS);
        assert!(!Desktop::read(Some(&written.text)).plays_sound());
    }

    #[test]
    fn what_is_not_known_stays() {
        let kept = json!({
            "version": 1,
            "settings": {
                "releaseChannel": "nightly",
                "daemon": { "later": 1 },
                "notifications": { "later": 1 },
            },
            "migrations": { "legacyRendererSettingsImported": true },
        });
        let mut own = Desktop::read(Some(&kept.to_string()));
        own.manage_daemon(false);
        let written = own.play_sound(false);
        let mut expected = kept;
        expected["settings"]["daemon"]["manageBuiltInDaemon"] = false.into();
        expected["settings"]["notifications"]["playSound"] = false.into();
        let written: Value = serde_json::from_str(&written.text).unwrap();
        assert_eq!(written, expected);
    }
}
