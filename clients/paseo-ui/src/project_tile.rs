//! The picture of a project that has no icon of its own: a letter on a color.

use gpui::prelude::*;
use gpui::{Div, Pixels, div};

use crate::color::Color;

/// The order is part of it: with another one, every project would change its color.
const IDENTITIES: [Color; 10] = [
    Color::hex(0x7a6aa8),
    Color::hex(0x3d7ea6),
    Color::hex(0x388068),
    Color::hex(0xa4673a),
    Color::hex(0xb05c80),
    Color::hex(0x6a70b8),
    Color::hex(0x368080),
    Color::hex(0xb06260),
    Color::hex(0x8f7838),
    Color::hex(0x5179b0),
];

/// The color that a project or a person has everywhere.
pub fn identity(key: &str) -> Color {
    let first_unit = |letter: char| u32::from(letter.encode_utf16(&mut [0; 2])[0]);
    let hash = key
        .chars()
        .map(first_unit)
        .fold(0_u32, |hash, unit| hash.wrapping_mul(31).wrapping_add(unit));
    IDENTITIES[hash as usize % IDENTITIES.len()]
}

/// The first letter of the last part of a name such as "owner/repository".
pub fn initial_of_last(name: &str) -> Option<String> {
    let last = name.trim().rsplit('/').find(|part| !part.is_empty());
    initial(last.unwrap_or(name))
}

/// The first letter of the whole name.
pub fn initial(name: &str) -> Option<String> {
    let first = name.trim().chars().next()?;
    first.to_uppercase().next().map(String::from)
}

/// `key` decides the color. The size of the letter is up to whoever draws it.
pub fn project_tile(key: &str, initial: Option<String>, size: Pixels) -> Div {
    div()
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded((size / 4.).round())
        .bg(identity(key))
        .text_color(Color::WHITE)
        .children(initial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_known_by_its_letter_and_color() {
        for (name, letter) in [
            ("owner/repository", Some("R")),
            ("ärger", Some("Ä")),
            (" x/ ", Some("X")),
            ("//", Some("/")),
            ("a/ß", Some("S")),
            ("", None),
        ] {
            assert_eq!(initial_of_last(name).as_deref(), letter, "{name:?}");
        }
        assert_eq!(initial(" owner/repository").as_deref(), Some("O"));
        // The original gives these the same.
        for (key, color) in [
            ("", 0),
            ("remote:github.com/a/b", 7),
            ("/work/ä", 3),
            ("😀", 7),
        ] {
            assert!(identity(key) == IDENTITIES[color], "{key:?}");
        }
    }
}
