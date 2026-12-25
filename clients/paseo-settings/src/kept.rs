//! Where the choices are kept, and how older ones get there.

use serde_json::{Map, Value, json};

use crate::choice::{PullRequestPlace, SendBehavior, ThemeChoice};
use crate::font::FontSize;
use crate::settings::{Device, Settings};

/// Where Paseo keeps the choices.
pub const SETTINGS: &str = "@paseo:app-settings";
/// Where an older Paseo kept them.
pub const SETTINGS_BEFORE: &str = "@paseo:settings";
/// Which one-time changes were made to them.
pub const MIGRATIONS: &str = "@paseo:settings-migrations";

const STEER: &str = "steer-default";
const LARGER_CONTENT: &str = "mobile-content-16";

/// A text to keep under a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    pub name: &'static str,
    pub text: String,
}

/// The choices, with everything that is kept beside them.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    settings: Settings,
    raw: Map<String, Value>,
}

impl Kept {
    pub const fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Changes a choice. What it gives back has to be written.
    pub fn change(&mut self, change: impl FnOnce(&mut Settings)) -> Write {
        change(&mut self.settings);
        if self.settings.theme != ThemeChoice::Plugin {
            self.raw.insert("pluginThemeSnapshot".into(), Value::Null);
        }
        self.write()
    }

    fn write(&mut self) -> Write {
        self.settings.write(&mut self.raw);
        Write {
            name: SETTINGS,
            text: Value::Object(self.raw.clone()).to_string(),
        }
    }
}

/// What [`load`] found.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub kept: Kept,
    /// To be written in this order.
    pub writes: Vec<Write>,
}

/// Reads the choices with `read`, which gives the text under a name.
pub fn load(device: Device, read: impl Fn(&str) -> Option<String>) -> Loaded {
    let get = |name| serde_json::from_str::<Value>(&read(name)?).ok();
    let (mut kept, is_old) = if let Some(value) = get(SETTINGS) {
        from_value(value, device)
    } else if let Some(value) = get(SETTINGS_BEFORE) {
        let (mut kept, _) = from_value(value, device);
        // There was one size for both.
        kept.settings.content_size = FontSize::unbounded(kept.settings.interface_size.pixels());
        (kept, true)
    } else {
        let settings = Settings::new(device);
        let raw = Map::new();
        (Kept { settings, raw }, true)
    };
    let mut writes = Vec::new();
    if is_old {
        writes.push(kept.write());
    }

    let mut done = get(MIGRATIONS)
        .and_then(|value| applied(&value))
        .unwrap_or_default();
    let known = done.len();
    let before = kept.settings.clone();
    let mut is_new = |name: &str| {
        let is_new = !done.iter().any(|done| done == name);
        if is_new {
            done.push(name.to_owned());
        }
        is_new
    };
    if is_new(STEER) && kept.settings.send_behavior == SendBehavior::Interrupt {
        kept.settings.send_behavior = SendBehavior::Steer;
    }
    if device == Device::Phone
        && is_new(LARGER_CONTENT)
        && kept.settings.content_size.pixels() == 15
    {
        kept.settings.content_size = FontSize::nearest(16);
    }
    if kept.settings != before {
        writes.push(kept.write());
    }
    if done.len() > known {
        let text = json!({ "applied": done }).to_string();
        writes.push(Write {
            name: MIGRATIONS,
            text,
        });
    }
    Loaded { kept, writes }
}

fn from_value(value: Value, device: Device) -> (Kept, bool) {
    // In both cases Paseo forgets everything that was kept, also what it does not know.
    let place = value.get("pullRequestOpenLocation");
    let is_place = place.is_none_or(|place| PullRequestPlace::read(place).is_some());
    match value {
        Value::Object(raw) if is_place => {
            let (settings, is_old) = Settings::read(&raw, device);
            (Kept { settings, raw }, is_old)
        }
        _ => {
            let settings = Settings::new(device);
            let raw = Map::new();
            (Kept { settings, raw }, false)
        }
    }
}

/// Which changes were made, or nothing if the text is no list of them.
fn applied(value: &Value) -> Option<Vec<String>> {
    let object = value.as_object().filter(|object| object.len() == 1)?;
    let list = object.get("applied")?.as_array()?;
    list.iter()
        .map(|name| name.as_str().map(str::to_owned))
        .collect()
}
