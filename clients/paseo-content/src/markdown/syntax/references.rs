//! Characters that stand for others: `\*`, `&amp;`, and a `\` at the end of a line.

use super::{
    code::Code,
    entities::{ENTITIES, WITHOUT_SEMICOLON},
    token::Kind,
    tokenizer::Tokenizer,
};

const NAME_MAX: usize = 31;
const DECIMAL_MAX: usize = 7;
const HEXADECIMAL_MAX: usize = 6;

pub async fn escape(t: &Tokenizer) -> bool {
    t.enter(Kind::CharacterEscape);
    t.mark(Kind::CharacterEscapeMarker);
    if !t.peek().await.is_punctuation() {
        return false;
    }
    t.mark(Kind::CharacterEscapeValue);
    t.exit();
    true
}

pub async fn hard_break(t: &Tokenizer) -> bool {
    t.enter(Kind::HardBreakEscape);
    t.consume();
    if !t.peek().await.is_line_ending() {
        return false;
    }
    t.exit();
    true
}

pub async fn reference(t: &Tokenizer) -> bool {
    t.enter(Kind::CharacterReference);
    t.mark(Kind::CharacterReferenceMarker);
    let (max, fits): (_, fn(Code) -> bool) = if t.peek().await.ascii() != b'#' {
        (NAME_MAX, Code::is_alphanumeric)
    } else {
        t.mark(Kind::CharacterReferenceMarkerNumeric);
        if matches!(t.peek().await.ascii(), b'x' | b'X') {
            t.mark(Kind::CharacterReferenceMarkerHexadecimal);
            (HEXADECIMAL_MAX, |code| code.ascii().is_ascii_hexdigit())
        } else {
            (DECIMAL_MAX, Code::is_digit)
        }
    };
    t.peek().await;
    let value = t.enter(Kind::CharacterReferenceValue);
    let start = t.now().index;
    let code = t.consume_while(fits).await;
    let size = t.now().index - start;
    if code.ascii() != b';' || size == 0 || size > max {
        return false;
    }
    t.exit();
    if max == NAME_MAX && named(&t.text_of(value)).is_none() {
        return false;
    }
    t.mark(Kind::CharacterReferenceMarker);
    t.exit();
    true
}

/// What a name such as `amp` stands for.
pub fn named(name: &str) -> Option<&'static str> {
    ENTITIES
        .binary_search_by_key(&name, |&(name, _)| name)
        .ok()
        .map(|index| ENTITIES[index].1)
}

/// The character with a number, or U+FFFD if it may not be in HTML.
pub fn numbered(digits: &str, base: u32) -> char {
    let number = u32::from_str_radix(digits, base).unwrap_or(u32::MAX);
    match number {
        0..=8 | 0x0b | 0x0e..=0x1f | 0x7f..=0x9f | 0xfdd0..=0xfdef => char::REPLACEMENT_CHARACTER,
        _ if number & 0xfffe == 0xfffe => char::REPLACEMENT_CHARACTER,
        _ => char::from_u32(number).unwrap_or(char::REPLACEMENT_CHARACTER),
    }
}

/// Replaces escapes and references as in a link's address or title.
pub fn decode(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['\\', '&']) {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let bytes = rest.as_bytes();
        if bytes[0] == b'\\' {
            let escapes = bytes.get(1).is_some_and(u8::is_ascii_punctuation);
            decoded.push(if escapes { bytes[1] as char } else { '\\' });
            rest = &rest[if escapes { 2 } else { 1 }..];
            continue;
        }
        let (size, value) = decode_reference(rest).unwrap_or((1, "&".into()));
        decoded.push_str(&value);
        rest = &rest[size..];
    }
    decoded + rest
}

/// The size and the value of the reference that the text starts with.
pub fn decode_reference(text: &str) -> Option<(usize, String)> {
    let end = text
        .bytes()
        .take(NAME_MAX + 2)
        .position(|byte| byte == b';')?;
    let name = &text[1..end];
    let fits = |digits: &str, max, base| {
        (1..=max).contains(&digits.len()) && digits.chars().all(|digit| digit.is_digit(base))
    };
    let value = match name.strip_prefix('#') {
        None => named(name)?.to_owned(),
        Some(number) => match number.strip_prefix(['x', 'X']) {
            Some(digits) if fits(digits, HEXADECIMAL_MAX, 16) => numbered(digits, 16).into(),
            None if fits(number, DECIMAL_MAX, 10) => numbered(number, 10).into(),
            _ => return None,
        },
    };
    Some((end + 1, value))
}

/// Replaces references in the value of an HTML attribute, as a browser does.
pub fn decode_attribute(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let (size, value) = attribute_reference(rest).unwrap_or((1, "&".into()));
        decoded.push_str(&value);
        rest = &rest[size..];
    }
    decoded + rest
}

fn attribute_reference(text: &str) -> Option<(usize, String)> {
    let count = |from: usize, fits: fn(&u8) -> bool| {
        from + text.as_bytes()[from..]
            .iter()
            .take_while(|byte| fits(byte))
            .count()
    };
    let has_semicolon = |end: usize| text[end..].starts_with(';');
    let Some(number) = text[1..].strip_prefix('#') else {
        let end = count(1, u8::is_ascii_alphanumeric);
        let name = &text[1..end];
        let is_known = has_semicolon(end)
            || WITHOUT_SEMICOLON.binary_search(&name).is_ok() && !text[end..].starts_with('=');
        let value = named(name).filter(|_| is_known)?;
        return Some((end + usize::from(has_semicolon(end)), value.to_owned()));
    };
    let (start, base, fits): (_, _, fn(&u8) -> bool) = match number.starts_with(['x', 'X']) {
        true => (3, 16, u8::is_ascii_hexdigit),
        false => (2, 10, u8::is_ascii_digit),
    };
    let end = count(start, fits);
    if end == start {
        return None;
    }
    let number = u32::from_str_radix(&text[start..end], base).unwrap_or(u32::MAX);
    let value = match number {
        0 => char::REPLACEMENT_CHARACTER,
        0x80..=0x9f => WINDOWS_1252[number as usize - 0x80],
        _ => char::from_u32(number).unwrap_or(char::REPLACEMENT_CHARACTER),
    };
    Some((end + usize::from(has_semicolon(end)), value.into()))
}

/// What the numbers from 128 to 159 mean in HTML.
#[rustfmt::skip]
const WINDOWS_1252: [char; 32] = [
    '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}', '\u{8f}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}', '\u{178}',
];
