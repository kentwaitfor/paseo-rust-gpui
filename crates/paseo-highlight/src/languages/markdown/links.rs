use super::elements::{ElementId, Elements};
use super::nodes::Kind;
use super::*;

const MAX_LABEL: usize = 999;

/// Whether a part of a link was found.
pub enum Found {
    Yes(ElementId),
    /// The text ends before the part does.
    Unfinished,
    No,
}

impl Found {
    pub fn element(self) -> Option<ElementId> {
        match self {
            Found::Yes(element) => Some(element),
            _ => None,
        }
    }
}

/// The three parts below start at `start` in the text, which is at `offset` in the file.
pub fn url(elements: &mut Elements, text: &[u16], start: usize, offset: usize) -> Found {
    if at(text, start) == ch('<') {
        for (place, unit) in text.iter().enumerate().skip(start + 1) {
            let c = i32::from(*unit);
            if c == ch('>') {
                return Found::Yes(elements.add(Kind::Url, start + offset, place + 1 + offset));
            }
            if c == ch('<') || c == NEW_LINE {
                return Found::No;
            }
        }
        return Found::Unfinished;
    }
    let mut depth = 0;
    let mut is_escaped = false;
    let mut place = start;
    while place < text.len() {
        let c = at(text, place);
        if is_blank(c) || c == ch(')') && depth == 0 && !is_escaped {
            break;
        }
        if is_escaped {
            is_escaped = false;
        } else if c == ch('(') {
            depth += 1;
        } else if c == ch(')') {
            depth -= 1;
        } else {
            is_escaped = c == ch('\\');
        }
        place += 1;
    }
    if place > start {
        Found::Yes(elements.add(Kind::Url, start + offset, place + offset))
    } else if place == text.len() {
        Found::Unfinished
    } else {
        Found::No
    }
}

pub fn title(elements: &mut Elements, text: &[u16], start: usize, offset: usize) -> Found {
    let first = at(text, start);
    let end = match u8::try_from(first).map(char::from) {
        Ok('"' | '\'') => first,
        Ok('(') => ch(')'),
        _ => return Found::No,
    };
    let mut is_escaped = false;
    for (place, unit) in text.iter().enumerate().skip(start + 1) {
        let c = i32::from(*unit);
        if is_escaped {
            is_escaped = false;
        } else if c == end {
            let title = elements.add(Kind::LinkTitle, start + offset, place + 1 + offset);
            return Found::Yes(title);
        } else {
            is_escaped = c == ch('\\');
        }
    }
    Found::Unfinished
}

/// A label in brackets. `needs_text` says that there must be more than blanks in it.
pub fn label(
    elements: &mut Elements,
    text: &[u16],
    start: usize,
    offset: usize,
    mut needs_text: bool,
) -> Found {
    let mut is_escaped = false;
    let first = start + 1;
    for (place, unit) in text.iter().enumerate().skip(first).take(MAX_LABEL) {
        let c = i32::from(*unit);
        if is_escaped {
            is_escaped = false;
        } else if c == ch(']') {
            if needs_text {
                return Found::No;
            }
            let label = elements.add(Kind::LinkLabel, start + offset, place + 1 + offset);
            return Found::Yes(label);
        } else {
            needs_text &= is_blank(c);
            if c == ch('[') {
                return Found::No;
            }
            is_escaped = c == ch('\\');
        }
    }
    Found::Unfinished
}
