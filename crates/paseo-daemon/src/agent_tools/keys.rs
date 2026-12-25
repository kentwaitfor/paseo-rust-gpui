//! Keys as agents write them, such as `C-r` or `S-Tab`.

use paseo_screen::InputModes;
use paseo_screen::keys::{FunctionKey, Key, Modifiers, encode};

/// What the text sends to a program with these modes. Text that names no key goes as it is.
pub fn sent(text: &str, modes: InputModes) -> String {
    let encoded = press(text).map(|(key, modifiers)| encode(key, modifiers, modes));
    let encoded = encoded.filter(|encoded| !encoded.is_empty());
    encoded.unwrap_or_else(|| text.into())
}

fn press(text: &str) -> Option<(Key, Modifiers)> {
    let mut modifiers = Modifiers::NONE;
    let mut name = text;
    while let Some((prefix, rest)) = name.split_at_checked(2)
        && !rest.is_empty()
    {
        match prefix {
            "C-" => modifiers.control = true,
            "M-" => modifiers.alt = true,
            "S-" => modifiers.shift = true,
            _ => break,
        }
        name = rest;
    }
    Some((key(name)?, modifiers))
}

fn key(name: &str) -> Option<Key> {
    let mut characters = name.chars();
    if let (Some(character), None) = (characters.next(), characters.next()) {
        let ends_line = matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}');
        return (!ends_line).then_some(Key::Char(character));
    }
    Some(match name {
        "Space" => Key::Char(' '),
        "Enter" => Key::Enter,
        "Tab" => Key::Tab,
        "BSpace" | "Backspace" => Key::Backspace,
        "Escape" => Key::Escape,
        "Up" | "ArrowUp" => Key::Up,
        "Down" | "ArrowDown" => Key::Down,
        "Left" | "ArrowLeft" => Key::Left,
        "Right" | "ArrowRight" => Key::Right,
        "Home" => Key::Home,
        "End" => Key::End,
        "Insert" => Key::Insert,
        "Delete" => Key::Delete,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        _ => {
            let number = name.strip_prefix('F')?;
            let plain = number.starts_with(|first| matches!(first, '1'..='9'));
            Key::Function(FunctionKey::new(number.parse().ok().filter(|_| plain)?)?)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table of the original's test, except its literal text.
    #[test]
    fn keys_send_what_the_original_sends() {
        for (text, expected, preamble) in [
            ("Down", "\x1b[B", ""),
            ("Up", "\x1b[A", ""),
            ("Left", "\x1b[D", ""),
            ("Right", "\x1b[C", ""),
            ("PageUp", "\x1b[5~", ""),
            ("PageDown", "\x1b[6~", ""),
            ("Home", "\x1b[H", ""),
            ("End", "\x1b[F", ""),
            ("Insert", "\x1b[2~", ""),
            ("Delete", "\x1b[3~", ""),
            ("F1", "\x1bOP", ""),
            ("F5", "\x1b[15~", ""),
            ("F12", "\x1b[24~", ""),
            ("S-Tab", "\x1b[Z", ""),
            ("C-r", "\x12", ""),
            ("M-b", "\x1bb", ""),
            ("C-M-Left", "\x1b[1;7D", ""),
            ("C-S-Up", "\x1b[1;6A", ""),
            ("C-Space", "\x00", ""),
            ("Enter", "\r", ""),
            ("Tab", "\t", ""),
            ("Escape", "\x1b", ""),
            ("Space", " ", ""),
            ("BSpace", "\x7f", ""),
            ("C-c", "\x03", ""),
            ("C-d", "\x04", ""),
            ("C-z", "\x1a", ""),
            ("C-l", "\x0c", ""),
            ("C-a", "\x01", ""),
            ("C-e", "\x05", ""),
            ("Down", "\x1bOB", "\x1b[?1h"),
            ("S-Enter", "\x1b[13;2u", "\x1b[=1;1u"),
            ("C-Enter", "\x1b[13;28;13;1;8;1_", "\x1b[?9001h"),
            ("echo hello\r", "echo hello\r", ""),
            ("\x1b[B", "\x1b[B", ""),
            ("UnknownKey", "UnknownKey", ""),
            ("constructor", "constructor", ""),
            ("__proto__", "__proto__", ""),
            ("", "", ""),
        ] {
            let modes = InputModes::from_preamble(preamble);
            assert_eq!(sent(text, modes), expected, "{text:?}");
        }
    }

    /// Found by asking the original's own function.
    #[test]
    fn odd_text_sends_what_the_original_sends() {
        for (text, expected) in [
            ("a", "a"),
            ("é", "é"),
            ("S-a", "A"),
            ("C-", "C-"),
            ("C-M-", "C-M-"),
            ("C--", "\r"),
            ("C-C-c", "\x03"),
            ("C-\n", "C-\n"),
            ("M-😀", "M-😀"),
            ("F0", "F0"),
            ("F05", "F05"),
            ("F13", "F13"),
            ("ArrowUp", "\x1b[A"),
            ("M-Backspace", "\x1b\x7f"),
        ] {
            assert_eq!(sent(text, InputModes::default()), expected, "{text:?}");
        }
    }
}
