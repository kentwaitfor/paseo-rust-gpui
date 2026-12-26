//! What Chromium calls the keys.

use paseo_browser_link::{Button, Held};

/// The number that pages see as `keyCode`, which is the one that Windows gives the key.
pub fn code(key: &str) -> i32 {
    match key {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" => 0x0D,
        "shift" => 0x10,
        "control" => 0x11,
        "alt" => 0x12,
        "escape" => 0x1B,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2D,
        "delete" => 0x2E,
        ";" | ":" => 0xBA,
        "=" | "+" => 0xBB,
        "," | "<" => 0xBC,
        "-" | "_" => 0xBD,
        "." | ">" => 0xBE,
        "/" | "?" => 0xBF,
        "`" | "~" => 0xC0,
        "[" | "{" => 0xDB,
        "\\" | "|" => 0xDC,
        "]" | "}" => 0xDD,
        "'" | "\"" => 0xDE,
        _ => match key.as_bytes() {
            [letter] if letter.is_ascii_alphanumeric() => letter.to_ascii_uppercase().into(),
            [b'f', number @ ..] => std::str::from_utf8(number)
                .ok()
                .and_then(|number| number.parse::<i32>().ok())
                .filter(|number| (1..=24).contains(number))
                .map_or(0, |number| 0x6F + number),
            _ => 0,
        },
    }
}

/// The number of the key on the keyboard, from which pages get `code`.
///
/// GPUI tells the name of a key and not which one it was, so this takes the place on a US keyboard.
#[cfg(target_os = "linux")]
pub fn native(key: &str) -> i32 {
    const ROWS: [(i32, &str); 4] = [
        (10, "1234567890-="),
        (24, "qwertyuiop[]"),
        (38, "asdfghjkl;'`"),
        (51, "\\zxcvbnm,./"),
    ];
    if let [byte] = key.as_bytes() {
        let found = ROWS.iter().find_map(|(first, row)| {
            row.bytes()
                .position(|letter| letter == byte.to_ascii_lowercase())
                .map(|at| first + at as i32)
        });
        return found.unwrap_or(0);
    }
    match key {
        "escape" => 9,
        "backspace" => 22,
        "tab" => 23,
        "enter" => 36,
        "control" => 37,
        "shift" => 50,
        "alt" => 64,
        "space" => 65,
        "home" => 110,
        "up" => 111,
        "pageup" => 112,
        "left" => 113,
        "right" => 114,
        "end" => 115,
        "down" => 116,
        "pagedown" => 117,
        "insert" => 118,
        "delete" => 119,
        _ => 0,
    }
}

/// Not worked out here: the Mac has numbers of its own.
#[cfg(not(target_os = "linux"))]
pub fn native(_key: &str) -> i32 {
    0
}

/// `cef_event_flags_t` for what is held.
pub fn flags(held: Held) -> u32 {
    let button = match held.button {
        None => 0,
        Some(Button::Left) => 1 << 4,
        Some(Button::Middle) => 1 << 5,
        Some(Button::Right) => 1 << 6,
    };
    u32::from(held.shift) << 1
        | u32::from(held.control) << 2
        | u32::from(held.alt) << 3
        | u32::from(held.platform) << 7
        | button
}

/// The flag of a key that repeats while it is held.
pub const REPEATED: u32 = 1 << 13;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_numbers_that_pages_expect() {
        assert_eq!(code("a"), 65);
        assert_eq!(code("7"), 55);
        assert_eq!(code("f1"), 112);
        assert_eq!(code("f"), 70);
        assert_eq!(code("に"), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn keys_have_their_place_on_a_us_keyboard() {
        assert_eq!(native("1"), 10);
        assert_eq!(native("p"), 33);
        assert_eq!(native("a"), 38);
        assert_eq!(native("z"), 52);
        assert_eq!(native("/"), 61);
    }
}
