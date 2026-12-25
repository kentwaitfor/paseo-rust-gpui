//! Which letters of a text to mark, so that people see why it was found.

use std::iter::once;
use std::ops::Range;

use crate::{Fit, Found, Leniency, Search, Text, Word, is_in_word};

/// The parts of the text, in bytes, that words of the search are in. They are in order and apart.
///
/// Words that are not in this text are left out, because they can be in another one of the same
/// thing.
pub fn mark(text: &str, search: &Search, leniency: Leniency) -> Vec<Range<usize>> {
    let lower = Text::new(text);
    let words = search.words().iter();
    let parts = words.flat_map(|word| match word.find(&lower, leniency) {
        Some(found) => parts(word, &lower, found, text),
        None => vec![],
    });
    let mut parts: Vec<_> = parts.collect();
    parts.sort_by_key(|part| part.start);
    let mut marked: Vec<Range<usize>> = vec![];
    for part in parts {
        match marked.last_mut() {
            Some(last) if part.start <= last.end => last.end = last.end.max(part.end),
            _ => marked.push(part),
        }
    }
    let marked = marked.into_iter();
    let marked = marked.map(|part| byte(text, part.start)..byte(text, part.end));
    marked.filter(|part| !part.is_empty()).collect()
}

/// In UTF-16 units.
fn parts(Word(wanted): &Word, lower: &Text, found: Found, text: &str) -> Vec<Range<usize>> {
    let Found { fit, at, .. } = found;
    let Text(lower) = lower;
    match fit {
        // The small letters can be more than the text has.
        Fit::Exact => once(0..text.encode_utf16().count()).collect(),
        Fit::Scattered => {
            let mut wanted = wanted.iter().peekable();
            let places = lower.iter().enumerate().skip(at);
            let places = places.filter(|(_, unit)| wanted.next_if_eq(unit).is_some());
            places.map(|(place, _)| place..place + 1).collect()
        }
        // The wrong letters are not there to point at.
        Fit::Mistaken => {
            let word = lower[at..].iter().take_while(|unit| is_in_word(**unit));
            once(at..at + word.count()).collect()
        }
        _ => once(at..at + wanted.len()).collect(),
    }
}

/// Where the letter with this UTF-16 unit begins, or the end.
fn byte(text: &str, unit: usize) -> usize {
    let mut units = 0;
    let mut letters = text.char_indices();
    let letter = letters.find(|(_, letter)| {
        units += letter.len_utf16();
        units > unit
    });
    letter.map_or(text.len(), |(at, _)| at)
}
