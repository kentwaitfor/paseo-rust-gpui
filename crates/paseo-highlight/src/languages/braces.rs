//! Finds the brace that closes JavaScript in the text of a page, without reading the code.

use super::characters::*;
use super::embedded::slice;

const QUOTES: [i32; 3] = [ch('"'), ch('\''), ch('`')];
/// Texts in backquotes that are nested deeper go on to the end.
const MAX_NESTING: usize = 32;
#[rustfmt::skip]
const WORDS_BEFORE_REGEX: [&str; 17] = [
    "return", "typeof", "instanceof", "in", "of", "new", "void", "delete", "yield", "await", "case", "do", "else",
    "throw", "extends", "assert", "with",
];

fn at(text: &[u16], place: usize) -> i32 {
    text.get(place).map_or(-1, |unit| i32::from(*unit))
}

fn is_name(c: i32) -> bool {
    is_word(c) || c == ch('$')
}

fn starts_regex(text: &[u16], place: usize) -> bool {
    let is_blank = |c: &u16| matches!(i32::from(*c), SPACE | TAB | NEW_LINE | CARRIAGE_RETURN);
    let Some(last) = text[..place].iter().rposition(|c| !is_blank(c)) else {
        return true;
    };
    let c = at(text, last);
    if is_digit(c) || [ch(')'), ch(']'), ch('}'), ch('<')].contains(&c) || QUOTES.contains(&c) {
        return false;
    }
    if c == ch('>') {
        return last > 0 && at(text, last - 1) == ch('=');
    }
    if !is_name(c) {
        return true;
    }
    let before = text[..last].iter().rposition(|c| !is_name(i32::from(*c)));
    let word = &text[before.map_or(0, |before| before + 1)..=last];
    WORDS_BEFORE_REGEX
        .iter()
        .any(|known| known.encode_utf16().eq(word.iter().copied()))
}

/// The first place from `from` on where these characters are.
fn after(text: &[u16], from: usize, wanted: &[char]) -> Option<usize> {
    let is_wanted = |units: &[u16]| {
        let mut pairs = units.iter().zip(wanted);
        pairs.all(|(unit, c)| i32::from(*unit) == ch(*c))
    };
    let rest = slice(text, from..text.len());
    let found = rest.windows(wanted.len()).position(is_wanted)?;
    Some(from + found)
}

fn skip_regex(text: &[u16], start: usize) -> usize {
    let mut is_in_class = false;
    let mut place = start + 1;
    while place < text.len() {
        let c = at(text, place);
        if is_line_break(c) {
            return place;
        } else if c == ch('\\') {
            place += 1;
        } else if is_in_class {
            is_in_class = c != ch(']');
        } else if c == ch('[') {
            is_in_class = true;
        } else if c == ch('/') {
            return place;
        }
        place += 1;
    }
    text.len() - 1
}

fn skip_text(text: &[u16], start: usize, nesting: usize) -> usize {
    let quote = at(text, start);
    let last = text.len() - 1;
    let mut place = start + 1;
    while place < text.len() {
        let c = at(text, place);
        if c == ch('\\') {
            place += 1;
        } else if c == quote {
            return place;
        } else if quote == ch('`') && c == ch('$') && at(text, place + 1) == ch('{') {
            if nesting >= MAX_NESTING {
                return last;
            }
            place = find(text, place + 2, |_| true, nesting + 1).unwrap_or(last);
        }
        place += 1;
    }
    last
}

/// The first `}` from `start` on that closes nothing after it, and for which `is_end` holds. Strings, comments and
/// regular expressions don't count.
pub fn find_closing(
    text: &[u16],
    start: usize,
    is_end: impl Fn(usize) -> bool + Copy,
) -> Option<usize> {
    find(text, start, is_end, 0)
}

fn find(
    text: &[u16],
    start: usize,
    is_end: impl Fn(usize) -> bool,
    nesting: usize,
) -> Option<usize> {
    let mut depth = 0usize;
    let mut place = start;
    while place < text.len() {
        let (c, next) = (at(text, place), at(text, place + 1));
        let last = text.len() - 1;
        if c == ch('/') && next == ch('/') {
            place = after(text, place + 2, &['\n']).unwrap_or(last);
        } else if c == ch('/') && next == ch('*') {
            place = after(text, place + 2, &['*', '/']).map_or(last, |end| end + 1);
        } else if c == ch('/') && starts_regex(text, place) {
            place = skip_regex(text, place);
        } else if QUOTES.contains(&c) {
            place = skip_text(text, place, nesting);
        } else if c == ch('{') {
            depth += 1;
        } else if c == ch('}') {
            match depth.checked_sub(1) {
                Some(outer) => depth = outer,
                None if is_end(place) => return Some(place),
                None => {}
            }
        }
        place += 1;
    }
    None
}
