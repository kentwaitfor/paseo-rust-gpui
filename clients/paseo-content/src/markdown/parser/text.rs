//! What md4c asks about characters. The source is read as bytes, and past its end stands a zero.

use super::unicode::{FOLD_TO_ONE, FOLD_TO_THREE, FOLD_TO_TWO, PUNCTUATION};

/// A stretch of the source, without its line ending. `indent` counts for code and HTML only.
#[derive(Clone, Copy, Debug, Default)]
pub struct Line {
    pub beg: usize,
    pub end: usize,
    pub indent: usize,
}

pub fn is_blank(c: u8) -> bool {
    matches!(c, b' ' | b'\t')
}

pub fn is_newline(c: u8) -> bool {
    matches!(c, b'\r' | b'\n')
}

pub fn is_whitespace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | 0x0b | 0x0c)
}

pub fn is_control(c: u8) -> bool {
    c.is_ascii_control()
}

pub fn is_unicode_whitespace(c: u32) -> bool {
    match c {
        0..=0x7f => is_whitespace(c as u8),
        0xa0 | 0x1680 | 0x2000..=0x200a | 0x202f | 0x205f | 0x3000 => true,
        _ => false,
    }
}

fn in_ranges<T>(table: &[T], range: impl Fn(&T) -> (u32, u32), c: u32) -> Option<&T> {
    let after = table.partition_point(|entry| range(entry).0 <= c);
    table[..after].last().filter(|entry| c <= range(entry).1)
}

pub fn is_unicode_punctuation(c: u32) -> bool {
    in_ranges(PUNCTUATION, |range| *range, c).is_some()
}

fn is_tail(c: u8) -> bool {
    c & 0xc0 == 0x80
}

/// The character at `at`, and its length.
pub fn decode(text: &[u8], at: usize) -> (u32, usize) {
    let Some(&first) = text.get(at) else {
        return (0, 1);
    };
    let length = match first {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    };
    match text.get(at + 1..at + length) {
        Some(tail) if length > 1 && tail.iter().all(|c| is_tail(*c)) => {
            let head = u32::from(first) & (0x7f >> length);
            (
                tail.iter()
                    .fold(head, |code, c| code << 6 | u32::from(c & 0x3f)),
                length,
            )
        }
        _ => (u32::from(first), 1),
    }
}

/// The character that ends right before `at`, which is not the start of the text.
pub fn decode_before(text: &[u8], at: usize) -> u32 {
    let mut start = at - 1;
    while start > 0 && at - start < 4 && is_tail(text[start]) {
        start -= 1;
    }
    let (code, length) = decode(text, start);
    if start + length == at {
        code
    } else {
        u32::from(text[at - 1])
    }
}

fn fold(c: u32, into: &mut Vec<u32>) {
    let moved = |from: u32, to: u32| {
        if from + 1 == to {
            // Capitals and small letters take turns.
            if c & 1 == from & 1 { c + 1 } else { c }
        } else {
            to + (c - from)
        }
    };
    if c <= 0x7f {
        into.push(u32::from((c as u8).to_ascii_lowercase()));
    } else if let Some((from, _, to)) = in_ranges(FOLD_TO_ONE, |entry| (entry.0, entry.1), c) {
        into.push(if c == *from { *to } else { moved(*from, *to) });
    } else if let Some((from, _, to)) = in_ranges(FOLD_TO_TWO, |entry| (entry.0, entry.1), c) {
        into.extend([
            if c == *from {
                to[0]
            } else {
                moved(*from, to[0])
            },
            to[1],
        ]);
    } else if let Some((_, to)) = in_ranges(FOLD_TO_THREE, |entry| (entry.0, entry.0), c) {
        into.extend(to);
    } else {
        into.push(c);
    }
}

/// What makes two link labels the same. Space at the end counts, as in md4c.
pub fn label_key(label: &[u8]) -> Vec<u32> {
    let mut key = Vec::with_capacity(label.len());
    let mut at = 0;
    let mut after_space = true;
    while at < label.len() {
        let (code, length) = decode(label, at);
        if is_unicode_whitespace(code) || is_newline(label[at]) {
            if !after_space {
                key.push(u32::from(b' '));
            }
            after_space = true;
        } else {
            fold(code, &mut key);
            after_space = false;
        }
        at += length;
    }
    key
}

/// The end of the entity that starts at `beg` with `&`, such as `&amp;`.
pub fn entity_end(text: &[u8], beg: usize, max_end: usize) -> Option<usize> {
    let at = |off: usize| if off < max_end { text[off] } else { 0 };
    let run = |from: usize, most: usize, is_part: fn(&u8) -> bool| {
        text[from..max_end]
            .iter()
            .take(most)
            .take_while(|c| is_part(c))
            .count()
    };
    let off = beg + 1;
    let (from, length, allowed) =
        if off + 2 < max_end && at(off) == b'#' && matches!(at(off + 1), b'x' | b'X') {
            (off + 2, run(off + 2, 9, u8::is_ascii_hexdigit), 1..=6)
        } else if off + 1 < max_end && at(off) == b'#' {
            (off + 1, run(off + 1, 9, u8::is_ascii_digit), 1..=7)
        } else {
            if !at(off).is_ascii_alphabetic() {
                return None;
            }
            (off, run(off, 49, u8::is_ascii_alphanumeric), 2..=48)
        };
    (allowed.contains(&length) && at(from + length) == b';').then_some(from + length + 1)
}

/// A link's address or title without the backslashes that escape something.
pub fn unescape(raw: &[u8]) -> String {
    let mut text = Vec::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        if raw[at] == b'\\'
            && raw
                .get(at + 1)
                .is_some_and(|c| c.is_ascii_punctuation() || is_newline(*c))
        {
            at += 1;
        }
        text.push(raw[at]);
        at += 1;
    }
    string(&text)
}

pub fn string(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
