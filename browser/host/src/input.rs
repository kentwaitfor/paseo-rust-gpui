//! Turns the app's pointer and keys into Chromium's.

use std::os::raw::c_int;

use cef::*;
use paseo_browser_link::{Held, Key, Point};

use crate::keys;

/// The text that a new one takes the place of: none. CEF ignores a call without this.
pub const NOWHERE: Range = Range {
    from: u32::MAX,
    to: u32::MAX,
};

pub fn pointer(at: Point, held: Held) -> MouseEvent {
    MouseEvent {
        x: at.x.floor() as c_int,
        y: at.y.floor() as c_int,
        modifiers: keys::flags(held),
    }
}

pub fn key_event(kind: KeyEventType, key: &Key, held: Held) -> KeyEvent {
    let mut event = KeyEvent {
        type_: kind,
        modifiers: keys::flags(held),
        windows_key_code: keys::code(&key.name),
        native_key_code: key
            .number
            .map_or_else(|| keys::native(&key.name), |number| number as c_int),
        ..Default::default()
    };
    if let Some(unit) = key
        .plain
        .as_deref()
        .and_then(|plain| plain.encode_utf16().next())
        .or_else(|| keys::letter(&key.name))
    {
        event.character = unit;
        event.unmodified_character = unit;
    }
    event
}

pub fn key_down(host: &BrowserHost, key: &Key, text: Option<String>, repeated: bool, held: Held) {
    let units: Vec<u16> = match (key.name.as_str(), &text) {
        // Pages and text boxes take Enter from the letter, not from the key.
        ("enter", _) => vec![u16::from(b'\r')],
        (_, Some(text)) => text.encode_utf16().collect(),
        (_, None) => Vec::new(),
    };
    let mut event = key_event(KeyEventType::RAWKEYDOWN, key, held);
    if repeated {
        event.modifiers |= keys::REPEATED;
    }
    if let [unit] = units[..] {
        event.character = unit;
        if key.plain.is_none() {
            event.unmodified_character = unit;
        }
    }
    host.send_key_event(Some(&event));
    match (units.as_slice(), text) {
        ([_], _) => {
            event.type_ = KeyEventType::CHAR;
            event.windows_key_code = event.character.into();
            host.send_key_event(Some(&event));
        }
        ([_, _, ..], Some(text)) => {
            host.ime_commit_text(Some(&text.as_str().into()), Some(&NOWHERE), 0)
        }
        _ => {}
    }
}
