//! A key of the window as the shortcuts know it, with the names of a browser.

use gpui::{Keystroke, Modifiers};
use paseo_shortcuts::Press;

/// What the keys with a sign write with Shift, on an American keyboard.
const SIGNS: [(&str, &str, &str); 21] = [
    ("0", ")", "Digit0"),
    ("1", "!", "Digit1"),
    ("2", "@", "Digit2"),
    ("3", "#", "Digit3"),
    ("4", "$", "Digit4"),
    ("5", "%", "Digit5"),
    ("6", "^", "Digit6"),
    ("7", "&", "Digit7"),
    ("8", "*", "Digit8"),
    ("9", "(", "Digit9"),
    ("-", "_", "Minus"),
    ("=", "+", "Equal"),
    ("\\", "|", "Backslash"),
    ("[", "{", "BracketLeft"),
    ("]", "}", "BracketRight"),
    (";", ":", "Semicolon"),
    ("'", "\"", "Quote"),
    (",", "<", "Comma"),
    (".", ">", "Period"),
    ("`", "~", "Backquote"),
    ("/", "?", "Slash"),
];

/// `None` for a modifier on its own. `held` are the modifiers as the window knows them, because GPUI
/// leaves out the Shift that a sign needs.
///
/// GPUI does not tell the place of a key, so this takes the one of an American keyboard.
pub fn pressed(key: &Keystroke, held: Modifiers) -> Option<Press> {
    if key.is_modifier_key() {
        return None;
    }
    let own = &*key.key;
    let sign = SIGNS
        .iter()
        .find(|(plain, shifted, _)| own == *plain || own == *shifted);
    let is_shifted = sign.is_some_and(|(_, shifted, _)| own == *shifted);
    let (name, place) = match own {
        "left" => ("ArrowLeft", "ArrowLeft"),
        "right" => ("ArrowRight", "ArrowRight"),
        "up" => ("ArrowUp", "ArrowUp"),
        "down" => ("ArrowDown", "ArrowDown"),
        "pageup" => ("PageUp", "PageUp"),
        "pagedown" => ("PageDown", "PageDown"),
        "space" => (" ", "Space"),
        "enter" => ("Enter", "Enter"),
        "backspace" => ("Backspace", "Backspace"),
        "escape" => ("Escape", "Escape"),
        "tab" => ("Tab", "Tab"),
        "delete" => ("Delete", "Delete"),
        "home" => ("Home", "Home"),
        "end" => ("End", "End"),
        "insert" => ("Insert", "Insert"),
        own => (own, sign.map_or("", |(_, _, place)| place)),
    };
    let is_function_key = || {
        own.strip_prefix('f')
            .is_some_and(|it| it.parse::<u8>().is_ok())
    };
    let (key_name, place) = match own.as_bytes() {
        [letter @ (b'a'..=b'z' | b'A'..=b'Z')] => {
            let letter = char::from(letter.to_ascii_uppercase());
            (own.to_owned(), format!("Key{letter}"))
        }
        _ if is_function_key() => (own.to_uppercase(), own.to_uppercase()),
        _ => (name.to_owned(), place.to_owned()),
    };
    let modifiers = key.modifiers;
    Some(Press {
        key: key_name,
        place,
        ctrl: modifiers.control,
        alt: modifiers.alt,
        shift: modifiers.shift || is_shifted || sign.is_some() && held.shift,
        meta: modifiers.platform,
        repeats: false,
    })
}

#[cfg(test)]
mod tests {
    use paseo_shortcuts::{Action, Changes, Focus, Platform, Shortcuts, Situation};

    use super::*;

    fn read(keys: &'static str) -> Option<Press> {
        pressed(&Keystroke::parse(keys).expect("a key"), Modifiers::none())
    }

    /// What a key does on Linux while nothing has the focus.
    fn done(keys: &'static str) -> Vec<Action> {
        let now = Situation {
            platform: Platform {
                is_mac: false,
                is_desktop: true,
            },
            focus: Focus::Other,
            has_command_center: false,
        };
        let shortcuts = Shortcuts::new(Changes::default());
        let press = read(keys).expect("no modifier");
        let found = shortcuts.find(&press, &now, std::time::Duration::ZERO, |_| true);
        found.runs.iter().map(|run| run.action).collect()
    }

    #[test]
    fn signs_have_the_shift_that_they_need() {
        // As Linux and macOS tell it, and as it can be written in a test.
        assert_eq!(done("?"), [Action::ToggleShortcuts]);
        assert_eq!(done("ctrl-~"), [Action::NewTerminal]);
        assert_eq!(done("ctrl-shift-`"), [Action::NewTerminal]);
        assert_eq!(done("ctrl-`"), [Action::ToggleExplorer]);
        assert_eq!(done("ctrl-,"), [Action::ToggleSettings]);
        assert_eq!(done("ctrl-["), [Action::PreviousWorkspace]);
    }

    #[test]
    fn named_keys_and_numbers_are_found() {
        assert_eq!(done("ctrl-tab"), [Action::SwitchWorkspace]);
        assert_eq!(done("ctrl-shift-tab"), [Action::SwitchWorkspaceBack]);
        assert_eq!(done("ctrl-shift-backspace"), [Action::ArchiveWorkspace]);
        assert_eq!(done("ctrl-3"), [Action::JumpToWorkspace]);
        assert_eq!(done("escape"), [Action::InterruptAgent]);
        let function = read("f5").expect("a key");
        assert_eq!((&*function.key, &*function.place), ("F5", "F5"));
        let letter = read("shift-f").expect("a key");
        assert_eq!((&*letter.key, &*letter.place), ("f", "KeyF"));
        assert!(letter.shift);
    }

    #[test]
    fn a_modifier_alone_is_no_key() {
        assert_eq!(read("shift"), None);
        assert_eq!(read("control"), None);
    }

    #[test]
    fn the_window_knows_about_a_shift_that_the_key_does_not_tell() {
        // On a German keyboard, Shift and 7 write it.
        let slash = Keystroke::parse("/").expect("a key");
        assert!(pressed(&slash, Modifiers::shift()).is_some_and(|press| press.shift));
        assert!(!pressed(&slash, Modifiers::none()).is_some_and(|press| press.shift));
    }
}
