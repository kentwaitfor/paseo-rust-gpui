//! What keys send to the program, by Paseo's own rules.

use crate::InputModes;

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

    pub fn any(self) -> bool {
        self != Self::NONE
    }

    /// As the sequences of xterm count them.
    pub fn number(self) -> u8 {
        1 + u8::from(self.shift)
            + 2 * u8::from(self.alt)
            + 4 * u8::from(self.control)
            + 8 * u8::from(self.meta)
    }
}

/// The sequence of a key with this code.
pub fn tilde(code: u8, modifiers: Modifiers) -> String {
    if modifiers.any() {
        format!("\x1b[{code};{}~", modifiers.number())
    } else {
        format!("\x1b[{code}~")
    }
}

pub fn function(FunctionKey(key): FunctionKey, modifiers: Modifiers) -> String {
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
        Key::Enter if any && modes.kitty_flags.any() => format!("\x1b[13;{number}u"),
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

    /// What only the original's own test of its encoder has. The rest is in the tests of those who
    /// use it.
    #[test]
    fn programs_that_ask_for_it_hear_of_enter_with_modifiers() {
        let control = Modifiers {
            control: true,
            ..Modifiers::NONE
        };
        let send = |modes| encode(Key::Enter, control, modes);
        let plain = InputModes::default();
        assert_eq!(send(plain), "\r");
        let kitty_flags = 1.into();
        assert_eq!(
            send(InputModes {
                kitty_flags,
                ..plain
            }),
            "\x1b[13;5u"
        );
        assert_eq!(
            send(InputModes {
                win32: true,
                ..plain
            }),
            "\x1b[13;28;13;1;8;1_"
        );
    }
}
