//! What Paseo's desktop app keeps for itself, apart from the other choices.

use serde_json::{Map, Value, json};

use crate::kept::Write;

/// Where the choices are kept.
pub const DESKTOP_SETTINGS: &str = "desktop-settings";

/// The choices, with everything that is kept beside them.
#[derive(Debug, Clone, PartialEq)]
pub struct Desktop {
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
        let sound = raw
            .get("settings")
            .and_then(|own| own["notifications"]["playSound"].as_bool());
        Self {
            plays_sound: sound.unwrap_or(true),
            raw,
        }
    }

    /// Whether the system plays a sound with a notice.
    pub const fn plays_sound(&self) -> bool {
        self.plays_sound
    }

    /// What it gives back has to be written.
    pub fn play_sound(&mut self, plays_sound: bool) -> Write {
        self.plays_sound = plays_sound;
        self.raw.insert("version".into(), 1.into());
        let settings = object(self.raw.entry("settings").or_insert(Value::Null));
        let own = object(settings.entry("notifications").or_insert(Value::Null));
        own.insert("playSound".into(), plays_sound.into());
        Write {
            name: DESKTOP_SETTINGS,
            text: Value::Object(self.raw.clone()).to_string(),
        }
    }
}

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
            "settings": { "releaseChannel": "nightly", "notifications": { "later": 1 } },
            "migrations": { "legacyRendererSettingsImported": true },
        });
        let written = Desktop::read(Some(&kept.to_string())).play_sound(false);
        let mut expected = kept;
        expected["settings"]["notifications"]["playSound"] = false.into();
        let written: Value = serde_json::from_str(&written.text).unwrap();
        assert_eq!(written, expected);
    }
}
