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
#[cfg(not(target_os = "macos"))]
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

/// The same with the Mac's numbers, for keys of which the window did not tell the number.
#[cfg(target_os = "macos")]
pub fn native(key: &str) -> i32 {
    // A space stands for a number of another key. The letter A has 0, so an unknown key needs one that no key has.
    const LETTERS: &str = "asdfhgzxcv bqweryt123465=97-80]ou[ip lj'k;\\,/nm.  `";
    const FUNCTIONS: [i32; 12] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111];
    const UNKNOWN: i32 = 0xFFFF;
    if let [byte] = key.as_bytes() {
        let found = LETTERS
            .bytes()
            .position(|letter| letter == byte.to_ascii_lowercase());
        return found.map_or(UNKNOWN, |at| at as i32);
    }
    if let Some(number) = key
        .strip_prefix('f')
        .and_then(|number| number.parse::<usize>().ok())
    {
        let found = number.checked_sub(1).and_then(|at| FUNCTIONS.get(at));
        return found.copied().unwrap_or(UNKNOWN);
    }
    match key {
        "enter" => 36,
        "tab" => 48,
        "space" => 49,
        "backspace" => 51,
        "escape" => 53,
        "shift" => 56,
        "alt" => 58,
        "control" => 59,
        "insert" => 114,
        "home" => 115,
        "pageup" => 116,
        "delete" => 117,
        "end" => 119,
        "pagedown" => 121,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        _ => UNKNOWN,
    }
}

/// The letter that a Mac gives a key that writes nothing. Without one, Chromium there takes the release of a key for
/// another press.
#[cfg(target_os = "macos")]
pub fn letter(key: &str) -> Option<u16> {
    if let [byte] = key.as_bytes() {
        return Some((*byte).into());
    }
    if let Some(number) = key
        .strip_prefix('f')
        .and_then(|number| number.parse::<u16>().ok())
    {
        return (1..=24).contains(&number).then(|| 0xF703 + number);
    }
    Some(match key {
        "tab" => 0x09,
        "enter" => 0x0D,
        "escape" => 0x1B,
        "space" => 0x20,
        "backspace" => 0x7F,
        "up" => 0xF700,
        "down" => 0xF701,
        "left" => 0xF702,
        "right" => 0xF703,
        "insert" => 0xF727,
        "delete" => 0xF728,
        "home" => 0xF729,
        "end" => 0xF72B,
        "pageup" => 0xF72C,
        "pagedown" => 0xF72D,
        _ => return None,
    })
}

#[cfg(not(target_os = "macos"))]
pub fn letter(_key: &str) -> Option<u16> {
    None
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

/// A key of macOS that changes or moves in a text, with what `keydown` calls it: `key`, `code` and Chromium's commands.
#[cfg(target_os = "macos")]
#[derive(Debug, PartialEq)]
pub struct Editing {
    pub key: &'static str,
    pub code: &'static str,
    pub command: &'static str,
}

/// What macOS makes of a key in a text. In a window, Chromium asks the system for this. Off screen it can't, and the key
/// would do nothing.
#[cfg(target_os = "macos")]
pub fn editing(key: &str, held: Held) -> Option<Editing> {
    let shift = held.shift;
    let is = |command, selecting| if shift { selecting } else { command };
    let (key, code, command) = match (key, held.platform, held.control, held.alt) {
        ("left", true, false, false) => (
            "ArrowLeft",
            "ArrowLeft",
            is(
                "moveToLeftEndOfLine",
                "moveToLeftEndOfLineAndModifySelection",
            ),
        ),
        ("right", true, false, false) => (
            "ArrowRight",
            "ArrowRight",
            is(
                "moveToRightEndOfLine",
                "moveToRightEndOfLineAndModifySelection",
            ),
        ),
        ("up", true, false, false) => (
            "ArrowUp",
            "ArrowUp",
            is(
                "moveToBeginningOfDocument",
                "moveToBeginningOfDocumentAndModifySelection",
            ),
        ),
        ("down", true, false, false) => (
            "ArrowDown",
            "ArrowDown",
            is(
                "moveToEndOfDocument",
                "moveToEndOfDocumentAndModifySelection",
            ),
        ),
        ("backspace", true, false, false) => ("Backspace", "Backspace", "deleteToBeginningOfLine"),
        ("a", false, true, false) => (
            is("a", "A"),
            "KeyA",
            is(
                "moveToBeginningOfParagraph",
                "moveToBeginningOfParagraphAndModifySelection",
            ),
        ),
        ("e", false, true, false) => (
            is("e", "E"),
            "KeyE",
            is(
                "moveToEndOfParagraph",
                "moveToEndOfParagraphAndModifySelection",
            ),
        ),
        ("b", false, true, false) => (
            is("b", "B"),
            "KeyB",
            is("moveBackward", "moveBackwardAndModifySelection"),
        ),
        ("f", false, true, false) => (
            is("f", "F"),
            "KeyF",
            is("moveForward", "moveForwardAndModifySelection"),
        ),
        ("p", false, true, false) => (
            is("p", "P"),
            "KeyP",
            is("moveUp", "moveUpAndModifySelection"),
        ),
        ("n", false, true, false) => (
            is("n", "N"),
            "KeyN",
            is("moveDown", "moveDownAndModifySelection"),
        ),
        ("d", false, true, false) if !shift => ("d", "KeyD", "deleteForward"),
        ("h", false, true, false) if !shift => ("h", "KeyH", "deleteBackward"),
        ("k", false, true, false) if !shift => ("k", "KeyK", "deleteToEndOfParagraph"),
        ("t", false, true, false) if !shift => ("t", "KeyT", "transpose"),
        ("y", false, true, false) if !shift => ("y", "KeyY", "yank"),
        _ => return None,
    };
    Some(Editing { key, code, command })
}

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

    #[cfg(target_os = "macos")]
    #[test]
    fn keys_have_the_numbers_and_letters_of_a_mac() {
        for (key, number) in [
            ("a", 0),
            ("Z", 6),
            ("b", 11),
            ("t", 17),
            ("5", 23),
            ("0", 29),
            ("p", 35),
            ("l", 37),
            (".", 47),
            ("`", 50),
            ("f1", 122),
            ("f12", 111),
            ("に", 0xFFFF),
        ] {
            assert_eq!(native(key), number, "{key}");
        }
        assert_eq!(letter("f1"), Some(0xF704));
        assert_eq!(letter("a"), Some(97));
        assert_eq!(letter("shift"), None);
    }
}
