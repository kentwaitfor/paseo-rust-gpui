//! Compares with what the original's own code says, as clients/compare/record-terminal.mjs
//! writes it down.

use paseo_terminal::keyboard::{
    FunctionKey, Key, Modifiers, Press, Reaction, System, as_xterm, encode,
};
use paseo_terminal::modes::{InputModes, KittyFlags, ModeTracker};
use paseo_terminal::mouse::{Action, Button, Encoding, Event, Place, Reporter, Tracking};
use serde_json::Value;

#[test]
#[ignore = "needs a record of the original, which clients/compare/check.mjs makes"]
fn it_says_what_the_original_says() {
    let file = std::env::var("PASEO_TERMINAL").expect("the file of record-terminal.mjs");
    let record = std::fs::read_to_string(file).unwrap();
    let mut wrong = vec![];
    let mut compared = [0; 4];
    for line in record.lines() {
        let line: Value = serde_json::from_str(line).unwrap();
        let (kind, right) = if let Some(press) = line.get("xterm") {
            (0, xterm(press) == expected(&line))
        } else if let Some(press) = line.get("paseo") {
            (1, paseo(press) == text(&line["sends"]))
        } else if let Some(outputs) = line.get("outputs") {
            (2, finds_modes(outputs))
        } else {
            (
                3,
                mouse(&line["mouse"]).as_deref() == line["sends"].as_str(),
            )
        };
        compared[kind] += 1;
        if !right {
            wrong.push(line);
        }
    }
    assert!(compared.iter().all(|&count| count > 500), "{compared:?}");
    let some = wrong.iter().take(20).map(|line| format!("{line}\n"));
    assert!(
        wrong.is_empty(),
        "{} differ, such as\n{}",
        wrong.len(),
        some.collect::<String>()
    );
}

fn xterm(press: &Value) -> Reaction {
    let system = match flag(&press["mac"]) {
        true => System::Mac,
        false => System::Other,
    };
    let modifiers = modifiers(&press["held"]);
    // Only a key that types something has a text.
    let typed = text(&press["text"]);
    let press_ = Press {
        key: key(&text(&press["key"])).unwrap(),
        modifiers,
        text: (typed.chars().count() == 1).then_some(&typed),
    };
    as_xterm(press_, flag(&press["cursor"]), system)
}

fn expected(line: &Value) -> Reaction {
    match (line["does"].as_str(), line["sends"].as_str()) {
        (Some("select-all"), _) => Reaction::SelectAll,
        (Some("page-up"), _) => Reaction::PageUp,
        (Some("page-down"), _) => Reaction::PageDown,
        (_, Some(sent)) => Reaction::Send(sent.into()),
        (_, None) => Reaction::Nothing,
    }
}

fn paseo(press: &Value) -> String {
    let Some(key) = key(&text(&press["key"])) else {
        return String::new();
    };
    encode(key, modifiers(&press["held"]), modes(&press["modes"]))
}

fn finds_modes(outputs: &Value) -> bool {
    let mut tracker = ModeTracker::default();
    outputs.as_array().unwrap().iter().all(|output| {
        tracker.feed(text(&output["output"]).as_bytes());
        let modes = &output["modes"];
        // They can be more than a number of JSON holds.
        let flags = tracker.modes().kitty_flags;
        let expected = InputModes {
            kitty_flags: flags,
            ..others(modes)
        };
        flags.to_string() == text(&modes["kittyKeyboardFlags"]) && tracker.modes() == expected
    })
}

fn mouse(event: &Value) -> Option<String> {
    let tracking = match &*text(&event["protocol"]) {
        "NONE" => Tracking::Off,
        "X10" => Tracking::Presses,
        "VT200" => Tracking::Buttons,
        "DRAG" => Tracking::Drags,
        _ => Tracking::Moves,
    };
    let encoding = match &*text(&event["encoding"]) {
        "DEFAULT" => Encoding::Bytes,
        "SGR" => Encoding::Sgr,
        _ => Encoding::SgrPixels,
    };
    let button = match event["button"].as_u64().unwrap() {
        0 => Some(Button::Left),
        1 => Some(Button::Middle),
        2 => Some(Button::Right),
        _ => None,
    };
    let action = match (&*text(&event["action"]), button) {
        ("move", button) => Action::Move(button),
        ("down", Some(button)) => Action::Press(button),
        ("down", None) => Action::WheelDown,
        (_, Some(button)) => Action::Release(button),
        (_, None) => Action::WheelUp,
    };
    let event = Event {
        action,
        place: Place {
            column: 4,
            row: 9,
            x: 35,
            y: 160,
        },
        modifiers: modifiers(&event["held"]),
    };
    Reporter::default().report(event, tracking, encoding)
}

/// `None` if the original's name is of a key that no keyboard has.
fn key(name: &str) -> Option<Key> {
    let mut characters = name.chars();
    if let (Some(only), None) = (characters.next(), characters.next()) {
        return Some(Key::Char(only));
    }
    Some(match name {
        "Enter" => Key::Enter,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        "Escape" => Key::Escape,
        "ArrowUp" => Key::Up,
        "ArrowDown" => Key::Down,
        "ArrowLeft" => Key::Left,
        "ArrowRight" => Key::Right,
        "Home" => Key::Home,
        "End" => Key::End,
        "Insert" => Key::Insert,
        "Delete" => Key::Delete,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        _ => Key::Function(FunctionKey::new(name.strip_prefix('F')?.parse().ok()?)?),
    })
}

fn modifiers(held: &Value) -> Modifiers {
    Modifiers {
        shift: flag(&held["shift"]),
        alt: flag(&held["alt"]),
        control: flag(&held["ctrl"]),
        meta: flag(&held["meta"]),
    }
}

fn modes(modes: &Value) -> InputModes {
    let flags = modes["kittyKeyboardFlags"].as_u64().unwrap();
    InputModes {
        kitty_flags: u32::try_from(flags).unwrap().into(),
        ..others(modes)
    }
}

/// Without the flags.
fn others(modes: &Value) -> InputModes {
    InputModes {
        kitty_flags: KittyFlags::default(),
        win32: flag(&modes["win32InputMode"]),
        application_cursor: flag(&modes["applicationCursorKeys"]),
        bracketed_paste: flag(&modes["bracketedPaste"]),
    }
}

fn flag(value: &Value) -> bool {
    value.as_bool().unwrap()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap().into()
}
