//! What keys send to the program.

use crate::modes::InputModes;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// The key that types this character without Shift, as `a`, `1` or `/`.
    Char(char),
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Insert,
    Delete,
    PageUp,
    PageDown,
    Function(FunctionKey),
}

/// F1 to F12.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FunctionKey(u8);

impl FunctionKey {
    pub const fn new(number: u8) -> Option<Self> {
        match number {
            1..=12 => Some(Self(number)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
    /// Command on a Mac, and the Windows key elsewhere.
    pub meta: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        shift: false,
        alt: false,
        control: false,
        meta: false,
    };

    fn any(self) -> bool {
        self != Self::NONE
    }

    /// As the sequences of xterm count them.
    fn number(self) -> u8 {
        1 + u8::from(self.shift)
            + 2 * u8::from(self.alt)
            + 4 * u8::from(self.control)
            + 8 * u8::from(self.meta)
    }
}

/// The modifier buttons over the keyboard of a phone. They hold until the next key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Held {
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
}

impl Held {
    fn any(self) -> bool {
        self != Self::default()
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
            let modifiers = Modifiers {
                shift: modifiers.shift || held.shift,
                alt: modifiers.alt || held.alt,
                control: modifiers.control || held.control,
                meta: modifiers.meta,
            };
            return Reaction::SendHeld(encode(typed_key(press), modifiers, modes));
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

fn tilde(code: u8, modifiers: Modifiers) -> String {
    if modifiers.any() {
        format!("\x1b[{code};{}~", modifiers.number())
    } else {
        format!("\x1b[{code}~")
    }
}

fn function(FunctionKey(key): FunctionKey, modifiers: Modifiers) -> String {
    match key {
        1..=4 => {
            let last = char::from(b'P' + key - 1);
            if modifiers.any() {
                format!("\x1b[1;{}{last}", modifiers.number())
            } else {
                format!("\x1bO{last}")
            }
        }
        5 => tilde(15, modifiers),
        6..=10 => tilde(key + 11, modifiers),
        _ => tilde(key + 12, modifiers),
    }
}

/// What a key sends by Paseo's own rules: for buttons on the screen, for held modifiers, and for
/// programs that tell Shift+Enter from Enter.
pub fn encode(key: Key, modifiers: Modifiers, modes: InputModes) -> String {
    let Modifiers {
        shift,
        alt,
        control,
        ..
    } = modifiers;
    let any = modifiers.any();
    let number = modifiers.number();
    let escaped = |text: &str| {
        if alt {
            format!("\x1b{text}")
        } else {
            text.into()
        }
    };
    let plain = |last: char| {
        if any {
            format!("\x1b[1;{number}{last}")
        } else {
            format!("\x1b[{last}")
        }
    };
    let arrow = |last: char| {
        if modes.application_cursor && !any {
            format!("\x1bO{last}")
        } else {
            plain(last)
        }
    };
    match key {
        // The original knows only keys of one UTF-16 unit.
        Key::Char(key) if key.len_utf16() > 1 => String::new(),
        Key::Char(key) => {
            let typed = if shift {
                key.to_uppercase().collect()
            } else {
                key.to_string()
            };
            escaped(&if control { with_control(&typed) } else { typed })
        }
        Key::Enter if modes.win32 && (shift || control || alt) => {
            let state = 16 * u8::from(shift) + 8 * u8::from(control) + 2 * u8::from(alt);
            format!("\x1b[13;28;13;1;{state};1_")
        }
        Key::Enter if any && modes.kitty_flags > 0 => format!("\x1b[13;{number}u"),
        Key::Enter => "\r".into(),
        Key::Tab if number == 2 => "\x1b[Z".into(),
        Key::Tab => escaped("\t"),
        Key::Backspace => escaped("\x7f"),
        Key::Escape => "\x1b".into(),
        Key::Up => arrow('A'),
        Key::Down => arrow('B'),
        Key::Right => arrow('C'),
        Key::Left => arrow('D'),
        Key::Home => plain('H'),
        Key::End => plain('F'),
        Key::Insert => tilde(2, modifiers),
        Key::Delete => tilde(3, modifiers),
        Key::PageUp => tilde(5, modifiers),
        Key::PageDown => tilde(6, modifiers),
        Key::Function(key) => function(key, modifiers),
    }
}

fn with_control(typed: &str) -> String {
    let mut characters = typed.chars();
    let (Some(character), None) = (characters.next(), characters.next()) else {
        return typed.into();
    };
    let mut large = character.to_uppercase();
    if let (Some(letter @ 'A'..='Z'), None) = (large.next(), large.next()) {
        return char::from(letter as u8 - 64).into();
    }
    match character {
        ' ' | '@' | '2' => '\0',
        '[' | '3' => '\x1b',
        '\\' | '4' => '\x1c',
        ']' | '5' => '\x1d',
        '^' | '6' => '\x1e',
        '_' | '/' | '7' => '\x1f',
        '8' | '?' => '\x7f',
        other => char::from((u32::from(other) & 0x1f) as u8),
    }
    .into()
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
                kitty_flags: 1,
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
}
