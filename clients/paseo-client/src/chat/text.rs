//! Texts as JavaScript sees them. The IDs of rows depend on it.

/// Whether `\s` matches it.
pub(super) fn is_space(char: char) -> bool {
    char == '\u{feff}' || (char.is_whitespace() && char != '\u{85}')
}

pub(super) fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// A piece of text without carriage returns.
pub(super) fn piece(text: &str) -> String {
    text.replace('\r', "")
}

pub(super) fn has_content(text: &str) -> bool {
    !text.chars().all(is_space)
}

pub(super) fn base36(number: i64) -> String {
    let mut left = number.unsigned_abs();
    let mut digits = vec![];
    loop {
        digits.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(left % 36) as usize]);
        left /= 36;
        if left == 0 {
            break;
        }
    }
    if number < 0 {
        digits.push(b'-');
    }
    digits.into_iter().rev().map(char::from).collect()
}

pub(super) fn hash(text: &str) -> String {
    let hash = text.encode_utf16().fold(0_i32, |hash, unit| {
        (hash << 5).wrapping_sub(hash).wrapping_add(unit.into())
    });
    base36(hash.unsigned_abs().into())
}

pub(super) fn encode_uri_component(text: &str) -> String {
    use std::fmt::Write;
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            encoded.push(byte.into());
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every expected value comes from Node.
    #[test]
    fn texts_are_as_in_javascript() {
        assert_eq!(hash("hello"), "1n1e4y");
        assert_eq!(hash("ä😀 and a longer text with more in it"), "bk3iag");
        assert_eq!(base36(1_766_620_800_000), "mjkoetc0");
        assert_eq!(encode_uri_component("a b/ä!"), "a%20b%2F%C3%A4!");
        assert_eq!(trim("\u{feff} a\u{85} "), "a\u{85}");
    }
}
