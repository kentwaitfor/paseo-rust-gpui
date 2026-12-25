//! Characters as JavaScript's own functions see them.

/// What `\s` fits, and what `trim` takes away.
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t'..='\r'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

pub fn is_blank(text: &str) -> bool {
    text.chars().all(is_space)
}

/// The byte at a place, if the text goes on so far.
pub fn at(text: &str, index: usize) -> Option<u8> {
    text.as_bytes().get(index).copied()
}

pub fn is_line_end(byte: Option<u8>) -> bool {
    matches!(byte, Some(b'\n' | b'\r'))
}

pub fn has_line_end(text: &str) -> bool {
    text.contains(['\n', '\r'])
}

pub fn is_space_or_tab(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

pub fn is_alphanumeric(byte: Option<u8>) -> bool {
    byte.is_some_and(|byte| byte.is_ascii_alphanumeric())
}

pub fn is_punctuation(byte: Option<u8>) -> bool {
    byte.is_some_and(|byte| byte.is_ascii_punctuation())
}

/// Where a run of the same byte ends.
pub fn run_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let Some(first) = bytes.get(start) else {
        return start;
    };
    start
        + bytes[start..]
            .iter()
            .take_while(|byte| *byte == first)
            .count()
}

pub fn find(text: &str, wanted: &str, from: usize) -> Option<usize> {
    let from = from.min(text.len());
    let found = text.as_bytes()[from..]
        .windows(wanted.len())
        .position(|part| part == wanted.as_bytes());
    found.map(|index| from + index)
}
