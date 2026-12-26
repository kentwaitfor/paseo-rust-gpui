//! What keys send to the program.

pub use paseo_screen::keys::{FunctionKey, Key, Modifiers, encode};
use paseo_screen::keys::{function, tilde};

use crate::modes::InputModes;

/// The modifier buttons over the keyboard of a phone. They hold until the next key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Held {
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
}

impl Held {
    pub(crate) fn any(self) -> bool {
        self != Self::default()
    }

    /// Together with those of the key itself.
    fn and(self, modifiers: Modifiers) -> Modifiers {
        Modifiers {
            shift: modifiers.shift || self.shift,
            alt: modifiers.alt || self.alt,
            control: modifiers.control || self.control,
            meta: modifiers.meta,
        }
    }

    /// What a button for a key over the keyboard sends.
    pub fn send(self, key: Key, modes: InputModes) -> String {
        encode(key, self.and(Modifiers::NONE), modes)
    }

    /// What becomes of input that did not come as a key. More than one character stays as it is.
    pub fn send_text(self, text: String, modes: InputModes) -> String {
        let mut characters = text.chars();
        let (Some(only), None) = (characters.next(), characters.next()) else {
            return text;
        };
        let key = match only {
            _ if !self.any() => return text,
            '\r' | '\n' => Key::Enter,
            '\t' => Key::Tab,
            '\x7f' | '\x08' => Key::Backspace,
            '\x1b' => Key::Escape,
            ' '..='~' => Key::Char(only.to_ascii_lowercase()),
            _ => return text,
        };
        self.send(key, modes)
    }
}

/// A key that went down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Press<'a> {
    pub key: Key,
    pub modifiers: Modifiers,
    /// What it types with its modifiers, if anything.
    pub text: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Mac,
    Other,
}

/// What else decides about a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Situation {
    pub system: System,
    pub modes: InputModes,
    pub held: Held,
    pub has_selection: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reaction {
    /// Send this, show the newest output, and drop the selection.
    Send(String),
    /// The same with a key that also uses up the held modifiers.
    SendHeld(String),
    Find,
    Copy,
    Paste,
    PageUp,
    PageDown,
    SelectAll,
    /// The terminal has no use for it, so shortcuts of the app may.
    Nothing,
}

/// What a key does in the terminal.
pub fn react(press: Press, situation: Situation) -> Reaction {
    let Press { key, modifiers, .. } = press;
    let Situation { system, modes, .. } = situation;
    if let Some(reaction) = shortcut(press, situation) {
        return reaction;
    }
    // Elsewhere, Control goes past Paseo's own rules, held modifiers and Enter included.
    let only_control = modifiers
        == Modifiers {
            control: true,
            ..Modifiers::NONE
        };
    if system == System::Mac || !only_control {
        let held = situation.held;
        if system == System::Mac
            && !held.any()
            && let Some(edits) = mac_editing(key, modifiers)
        {
            return Reaction::Send(edits.into());
        }
        if held.any() {
            return Reaction::SendHeld(encode(typed_key(press), held.and(modifiers), modes));
        }
        if key == Key::Enter && modifiers.any() && modes.tells_enters_apart() {
            return Reaction::Send(encode(key, modifiers, modes));
        }
    }
    as_xterm(press, modes.application_cursor, system)
}

/// The shortcuts of Paseo, and those that browsers bring along.
fn shortcut(press: Press, situation: Situation) -> Option<Reaction> {
    let Modifiers {
        shift,
        alt,
        control,
        meta,
    } = press.modifiers;
    if alt {
        return None;
    }
    if situation.system == System::Mac {
        return match press.key {
            _ if !meta || control || shift => None,
            Key::Char('f') => Some(Reaction::Find),
            Key::Char('c') => Some(Reaction::Copy),
            Key::Char('v') => Some(Reaction::Paste),
            _ => None,
        };
    }
    if meta {
        return None;
    }
    match (press.key, control, shift) {
        (Key::Char('f'), true, false) => Some(Reaction::Find),
        (Key::Char('c'), true, false) if situation.has_selection => Some(Reaction::Copy),
        (Key::Char('v'), true, _) | (Key::Insert, false, true) => Some(Reaction::Paste),
        (Key::Insert, true, false) => Some(Reaction::Copy),
        _ => None,
    }
}

/// What Mac users know from other text: to move and to delete by words and lines.
fn mac_editing(key: Key, modifiers: Modifiers) -> Option<&'static str> {
    if modifiers.control || modifiers.shift {
        return None;
    }
    match (modifiers.meta, modifiers.alt, key) {
        (true, false, Key::Left) => Some("\x01"),
        (true, false, Key::Right) => Some("\x05"),
        (true, false, Key::Backspace) => Some("\x15"),
        (false, true, Key::Left) => Some("\x1bb"),
        (false, true, Key::Right) => Some("\x1bf"),
        _ => None,
    }
}

/// Paseo takes the character that was typed, in lower case.
fn typed_key(press: Press) -> Key {
    let mut typed = press.text.unwrap_or_default().chars();
    match (press.key, typed.next(), typed.next()) {
        (Key::Char(_), Some(only), None) => {
            let mut small = only.to_lowercase();
            match (small.next(), small.next()) {
                (Some(small), None) => Key::Char(small),
                _ => Key::Char(only),
            }
        }
        (key, ..) => key,
    }
}

/// What a key sends by the rules of xterm.js, with Option as Meta.
pub fn as_xterm(press: Press, application_cursor: bool, system: System) -> Reaction {
    let Press {
        key,
        modifiers,
        text,
    } = press;
    let Modifiers {
        shift,
        alt,
        control,
        meta,
    } = modifiers;
    let any = modifiers.any();
    let number = modifiers.number();
    let cursor = |last: char| match (any, application_cursor) {
        (true, _) => format!("\x1b[1;{number}{last}"),
        (false, true) => format!("\x1bO{last}"),
        (false, false) => format!("\x1b[{last}"),
    };
    let escaped = |text: &str| {
        if alt {
            format!("\x1b{text}")
        } else {
            text.into()
        }
    };
    Reaction::Send(match key {
        Key::Backspace => escaped(if control { "\x08" } else { "\x7f" }),
        Key::Tab if shift => "\x1b[Z".into(),
        Key::Tab => "\t".into(),
        Key::Enter => escaped("\r"),
        Key::Escape => escaped("\x1b"),
        Key::Up | Key::Down | Key::Left | Key::Right if meta => return Reaction::Nothing,
        Key::Up => cursor('A'),
        Key::Down => cursor('B'),
        Key::Right => cursor('C'),
        Key::Left => cursor('D'),
        Key::Home => cursor('H'),
        Key::End => cursor('F'),
        Key::Insert if shift || control => return Reaction::Nothing,
        Key::Insert => "\x1b[2~".into(),
        Key::Delete => tilde(3, modifiers),
        Key::PageUp if shift => return Reaction::PageUp,
        Key::PageDown if shift => return Reaction::PageDown,
        Key::PageUp | Key::PageDown => {
            let code = if key == Key::PageUp { 5 } else { 6 };
            tilde(code, if control { modifiers } else { Modifiers::NONE })
        }
        Key::Function(key) => function(key, modifiers),
        Key::Char(key) => {
            let sent = if control && !shift && !alt && !meta {
                control_character(key).map(String::from)
            } else if alt && !meta {
                with_alt(key, shift, control)
            } else if system == System::Mac && meta && !alt && !control && !shift && key == 'a' {
                return Reaction::SelectAll;
            } else if control && shift {
                match key {
                    '-' => Some("\x1f".into()),
                    '2' => Some("\0".into()),
                    '6' => Some("\x1e".into()),
                    _ => None,
                }
            } else if !control && !alt && !meta {
                text.map(String::from)
            } else {
                None
            };
            match sent {
                Some(sent) if !sent.is_empty() => sent,
                _ => return Reaction::Nothing,
            }
        }
    })
}

fn control_character(key: char) -> Option<char> {
    let code = match key {
        'a'..='z' => key as u8 - b'a' + 1,
        ' ' => 0,
        '3'..='7' => key as u8 - b'3' + 27,
        '8' => 0x7f,
        '/' => 0x1f,
        '[' => 0x1b,
        '\\' => 0x1c,
        ']' => 0x1d,
        _ => return None,
    };
    Some(char::from(code))
}

/// Like the original, this assumes an American keyboard.
fn with_alt(key: char, shift: bool, control: bool) -> Option<String> {
    const PLAIN: &str = "0123456789;=,-./`[\\]'";
    const SHIFTED: &str = ")!@#$%^&*(:+<_>?~{|}\"";
    let character = match key {
        'a'..='z' if control => char::from(key as u8 - b'a' + 1),
        'a'..='z' if shift => key.to_ascii_uppercase(),
        'a'..='z' => key,
        ' ' if control => '\0',
        ' ' => ' ',
        _ => {
            let at = PLAIN.find(key)?;
            if shift {
                char::from(SHIFTED.as_bytes()[at])
            } else {
                key
            }
        }
    };
    Some(format!("\x1b{character}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTROL: Modifiers = Modifiers {
        control: true,
        ..Modifiers::NONE
    };
    const META: Modifiers = Modifiers {
        meta: true,
        ..Modifiers::NONE
    };
    const SHIFT: Modifiers = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };

    fn on(system: System) -> Situation {
        Situation {
            system,
            modes: InputModes::default(),
            held: Held::default(),
            has_selection: false,
        }
    }

    fn press(key: Key, modifiers: Modifiers) -> Press<'static> {
        Press {
            key,
            modifiers,
            text: None,
        }
    }

    fn sends(text: &str) -> Reaction {
        Reaction::Send(text.into())
    }

    #[test]
    fn control_c_copies_only_what_is_selected() {
        let copy = press(Key::Char('c'), CONTROL);
        let selected = |system| Situation {
            has_selection: true,
            ..on(system)
        };
        assert_eq!(react(copy, on(System::Other)), sends("\x03"));
        assert_eq!(react(copy, selected(System::Other)), Reaction::Copy);
        assert_eq!(react(copy, selected(System::Mac)), sends("\x03"));
        let copy = press(Key::Char('c'), META);
        assert_eq!(react(copy, on(System::Mac)), Reaction::Copy);
    }

    #[test]
    fn the_other_shortcuts_follow_the_system() {
        for (key, on_mac, elsewhere) in [
            ('f', Reaction::Find, Reaction::Find),
            ('v', Reaction::Paste, Reaction::Paste),
        ] {
            let key = Key::Char(key);
            assert_eq!(react(press(key, META), on(System::Mac)), on_mac);
            assert_eq!(react(press(key, CONTROL), on(System::Other)), elsewhere);
        }
        assert_eq!(
            react(press(Key::Char('f'), CONTROL), on(System::Mac)),
            sends("\x06")
        );
        assert_eq!(
            react(press(Key::Insert, SHIFT), on(System::Other)),
            Reaction::Paste
        );
    }

    #[test]
    fn macs_edit_by_words_and_lines() {
        let alt = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        assert_eq!(
            react(press(Key::Left, META), on(System::Mac)),
            sends("\x01")
        );
        assert_eq!(
            react(press(Key::Right, alt), on(System::Mac)),
            sends("\x1bf")
        );
        assert_eq!(
            react(press(Key::Right, alt), on(System::Other)),
            sends("\x1b[1;3C")
        );
    }

    #[test]
    fn enter_with_modifiers_is_told_apart_on_request() {
        let kitty = |system| Situation {
            modes: InputModes {
                kitty_flags: 1.into(),
                ..InputModes::default()
            },
            ..on(system)
        };
        let enter = press(Key::Enter, SHIFT);
        assert_eq!(react(enter, on(System::Other)), sends("\r"));
        assert_eq!(react(enter, kitty(System::Other)), sends("\x1b[13;2u"));
        let enter = press(Key::Enter, CONTROL);
        assert_eq!(react(enter, kitty(System::Mac)), sends("\x1b[13;5u"));
        // Paseo hands Control to xterm.js everywhere else.
        assert_eq!(react(enter, kitty(System::Other)), sends("\r"));
    }

    #[test]
    fn a_held_modifier_goes_with_the_next_key() {
        let situation = Situation {
            held: Held {
                control: true,
                ..Held::default()
            },
            ..on(System::Mac)
        };
        let typed = Press {
            text: Some("B"),
            ..press(Key::Char('b'), SHIFT)
        };
        assert_eq!(react(typed, situation), Reaction::SendHeld("\x02".into()));
    }

    #[test]
    fn a_held_modifier_goes_with_one_character_of_other_input() {
        let modes = InputModes::default();
        let control = Held {
            control: true,
            ..Held::default()
        };
        let sent = |held: Held, text: &str| held.send_text(text.into(), modes);
        assert_eq!(sent(control, "B"), "\x02");
        assert_eq!(sent(control, "ls"), "ls");
        assert_eq!(sent(control, "é"), "é");
        assert_eq!(sent(Held::default(), "B"), "B");
        let shift = Held {
            shift: true,
            ..Held::default()
        };
        assert_eq!(sent(shift, "\t"), "\x1b[Z");
        assert_eq!(control.send(Key::Left, modes), "\x1b[1;5D");
    }
}
