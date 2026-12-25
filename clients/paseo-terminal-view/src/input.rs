//! Tells `paseo-terminal` in its own words what GPUI says about keys and the mouse.

use gpui::{Keystroke, Modifiers, MouseButton, ScrollDelta};
use paseo_terminal::keyboard::{self, FunctionKey, Key, System};
use paseo_terminal::mouse::Button;
use paseo_terminal::terminal::Turn;

pub const SYSTEM: System = if cfg!(any(target_os = "macos", target_os = "ios")) {
    System::Mac
} else {
    System::Other
};

/// `None` for keys that do nothing in a terminal.
pub fn key(stroke: &Keystroke) -> Option<(Key, keyboard::Modifiers)> {
    let mut modifiers = modifiers(stroke.modifiers);
    let key = match stroke.key.as_str() {
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "escape" => Key::Escape,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "insert" => Key::Insert,
        "delete" => Key::Delete,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "space" => Key::Char(' '),
        name => {
            let mut all = name.chars();
            match (all.next()?, all.as_str()) {
                (only, "") => {
                    let (key, shifted) = without_shift(only);
                    modifiers.shift |= shifted;
                    Key::Char(key)
                }
                ('f', number) => Key::Function(FunctionKey::new(number.parse().ok()?)?),
                _ => return None,
            }
        }
    };
    Some((key, modifiers))
}

/// GPUI names a key after what it types, so Shift with 1 is a `!` without Shift. As in the
/// original, the keyboard is taken for an American one.
fn without_shift(character: char) -> (char, bool) {
    const PLAIN: &str = "`1234567890-=[]\\;',./";
    const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
    match SHIFTED.find(character) {
        Some(at) => (char::from(PLAIN.as_bytes()[at]), true),
        None => (character, false),
    }
}

pub fn modifiers(modifiers: Modifiers) -> keyboard::Modifiers {
    keyboard::Modifiers {
        shift: modifiers.shift,
        alt: modifiers.alt,
        control: modifiers.control,
        meta: modifiers.platform,
    }
}

pub fn button(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        MouseButton::Right => Some(Button::Right),
        MouseButton::Navigate(_) => None,
    }
}

/// How far a wheel turned, as Chromium would tell a page about it.
pub fn turn(delta: ScrollDelta) -> Turn {
    // A step of a wheel, in the points of a page.
    const STEP: f64 = 120.;
    match (delta, SYSTEM) {
        (ScrollDelta::Lines(lines), System::Mac) => {
            let up = f64::from(lines.y);
            Turn {
                up,
                down: -40. * up,
            }
        }
        // GPUI makes three lines of a step.
        (ScrollDelta::Lines(lines), System::Other) => {
            let up = f64::from(lines.y) / 3.;
            Turn {
                up,
                down: -STEP * up,
            }
        }
        (ScrollDelta::Pixels(pixels), system) => {
            let points = f64::from(pixels.y);
            let faster = if system == System::Mac { 3. } else { 1. };
            Turn {
                up: points * faster / STEP,
                down: -points,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_names_of_an_american_keyboard() {
        let read = |stroke| key(&Keystroke::parse(stroke).unwrap());
        let shift = keyboard::Modifiers {
            shift: true,
            ..keyboard::Modifiers::NONE
        };
        assert_eq!(read("shift-a"), Some((Key::Char('a'), shift)));
        assert_eq!(read("!"), Some((Key::Char('1'), shift)));
        assert_eq!(
            read("f5"),
            Some((
                Key::Function(FunctionKey::new(5).unwrap()),
                keyboard::Modifiers::NONE
            ))
        );
        assert_eq!(read("f"), Some((Key::Char('f'), keyboard::Modifiers::NONE)));
        assert_eq!(read("f13"), None);
        assert_eq!(read("mute"), None);
    }
}
