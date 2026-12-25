//! Questions about characters that several languages ask.

pub const NEW_LINE: i32 = 10;
pub const CARRIAGE_RETURN: i32 = 13;
pub const TAB: i32 = 9;
pub const SPACE: i32 = 32;

/// The number of an ASCII character, to compare with what comes next.
pub const fn ch(c: char) -> i32 {
    c as i32
}

fn is(c: i32, test: fn(&u8) -> bool) -> bool {
    u8::try_from(c).is_ok_and(|c| test(&c))
}

pub fn is_digit(c: i32) -> bool {
    is(c, u8::is_ascii_digit)
}

pub fn is_hex(c: i32) -> bool {
    is(c, u8::is_ascii_hexdigit)
}

pub fn is_letter(c: i32) -> bool {
    is(c, u8::is_ascii_alphabetic)
}

/// What `\w` in a regular expression matches.
pub fn is_word(c: i32) -> bool {
    is_letter(c) || is_digit(c) || c == ch('_')
}

pub fn is_line_break(c: i32) -> bool {
    matches!(c, NEW_LINE | CARRIAGE_RETURN)
}

/// Every space in Unicode that JavaScript and CSS know.
pub fn is_any_space(c: i32) -> bool {
    matches!(
        c,
        9..=13 | 32 | 133 | 160 | 5760 | 8192..=8202 | 8232 | 8233 | 8239 | 8287 | 12288
    )
}

/// What `\s` in a regular expression matches.
pub fn is_space(c: i32) -> bool {
    is_any_space(c) && c != 133 || c == 0xfeff
}
