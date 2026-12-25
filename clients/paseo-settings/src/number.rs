//! Numbers as JavaScript reads them.

use serde_json::Value;

/// What `trim` removes.
fn is_space(letter: char) -> bool {
    letter == '\u{feff}' || (letter.is_whitespace() && letter != '\u{85}')
}

pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `Number`, for a text that is not blank.
fn number(text: &str) -> Option<f64> {
    let text = trim(text);
    for (start, base) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        let same = |begin: &str| begin.eq_ignore_ascii_case(start);
        if text.get(..2).is_some_and(same) {
            let digits = &text[2..];
            let add = |sum: f64, digit: char| {
                Some(sum * f64::from(base) + f64::from(digit.to_digit(base)?))
            };
            return (!digits.is_empty()).then(|| digits.chars().try_fold(0., add))?;
        }
    }
    let is_plain = |letter: char| letter.is_ascii_digit() || "+-.eE".contains(letter);
    text.chars().all(is_plain).then(|| text.parse().ok())?
}

/// A number or a text with one, without its fraction and between the bounds.
pub fn whole(value: &Value, least: u32, most: u32) -> Option<u32> {
    let number = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => number(text),
        _ => None,
    }?;
    number
        .is_finite()
        .then(|| number.floor().clamp(f64::from(least), f64::from(most)) as u32)
}
