//! Finds a text in a text as CodeMirror does: capitals do not matter, and neither does how a letter
//! with an accent is written.

use std::ops::Range;

use icu_normalizer::{DecomposingNormalizer, DecomposingNormalizerBorrowed};

use super::buffer::{Change, Edit, Kind, Selection, Side};
use super::text::Text;

/// CodeMirror looks back in parts that are so long.
const PART: usize = 10_000;

/// What is looked for, and what comes in its place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    search: String,
    replacement: String,
    /// How letters are compared.
    plain: Vec<char>,
}

/// A place where it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub range: Range<usize>,
    /// Otherwise it begins or ends in the middle of a letter, as an "e" does in "é".
    pub is_precise: bool,
}

impl Query {
    pub fn new(search: impl Into<String>, replacement: impl Into<String>) -> Self {
        let search = search.into();
        let plain = normalizer().normalize(&search).to_lowercase();
        Self {
            plain: plain.chars().collect(),
            search,
            replacement: replacement.into(),
        }
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    pub fn replacement(&self) -> &str {
        &self.replacement
    }

    pub const fn is_empty(&self) -> bool {
        self.plain.is_empty()
    }

    /// Where it is in a part of the text, from the start on. No two of them overlap.
    pub fn matches<'a>(
        &'a self,
        text: &'a Text,
        part: Range<usize>,
    ) -> impl Iterator<Item = Match> + use<'a> {
        let mut finder = Finder::new(self, text, part);
        std::iter::from_fn(move || {
            finder.begun.clear();
            finder.next()
        })
    }

    /// The first one after a place, or else the first of all.
    fn next(&self, text: &Text, after: Range<usize>) -> Option<Match> {
        let whole = text.whole();
        let ahead = Finder::new(self, text, after.end..whole.len()).next();
        let found = ahead.or_else(|| {
            let end = ahead_of(whole, after.start, self.length());
            Finder::new(self, text, 0..end).next()
        });
        found.filter(|found| found.range != after)
    }

    fn previous(&self, text: &Text, before: Range<usize>) -> Option<Match> {
        let whole = text.whole();
        let found = self.last_in(text, 0..before.start).or_else(|| {
            let start = back_from(whole, before.end, self.length());
            self.last_in(text, start..whole.len())
        });
        found.filter(|found| found.range != before)
    }

    fn last_in(&self, text: &Text, part: Range<usize>) -> Option<Match> {
        let mut end = part.end;
        loop {
            let start = back_from(text.whole(), end, PART + self.length()).max(part.start);
            if let Some(last) = Finder::new(self, text, start..end).last() {
                return Some(last);
            }
            if start == part.start {
                return None;
            }
            end = back_from(text.whole(), end, PART);
        }
    }

    /// In the units in which JavaScript counts.
    fn length(&self) -> usize {
        self.search.encode_utf16().count()
    }
}

/// What is selected when somebody goes on to the next one.
pub fn find_next(query: &Query, text: &Text, selection: Selection) -> Option<Selection> {
    let at = selection.range().end;
    Some(chosen(&query.next(text, at..at)?))
}

pub fn find_previous(query: &Query, text: &Text, selection: Selection) -> Option<Selection> {
    let at = selection.range().start;
    Some(chosen(&query.previous(text, at..at)?))
}

/// Replaces what is selected if it is a match, and goes on to the next one.
pub fn replace_next(query: &Query, text: &Text, selection: Selection) -> Option<Edit> {
    let selected = selection.range();
    let found = query.next(text, selected.start..selected.start)?;
    let (changes, next) = if !found.is_precise {
        (Vec::new(), query.next(text, found.range))
    } else if found.range == selected {
        let change = Change::new(found.range.clone(), &query.replacement);
        (vec![change], query.next(text, found.range))
    } else {
        (Vec::new(), Some(found))
    };
    let next = next.map_or(selection, |next| chosen(&next));
    Some(Edit {
        selection: next.moved(&changes, Side::Before),
        changes,
        kind: Kind::Other,
    })
}

pub fn replace_all(query: &Query, text: &Text, selection: Selection) -> Option<Edit> {
    let changes: Vec<_> = query
        .matches(text, 0..text.whole().len())
        .filter(|found| found.is_precise)
        .map(|found| Change::new(found.range, &query.replacement))
        .collect();
    (!changes.is_empty()).then(|| Edit {
        selection: selection.moved(&changes, Side::Before),
        changes,
        kind: Kind::Other,
    })
}

fn chosen(found: &Match) -> Selection {
    Selection {
        anchor: found.range.start,
        head: found.range.end,
    }
}

const fn normalizer() -> DecomposingNormalizerBorrowed<'static> {
    DecomposingNormalizer::new_nfkd()
}

/// A match that may still come to an end.
struct Begun {
    from: usize,
    letters: usize,
    is_precise: bool,
}

struct Finder<'a> {
    query: &'a [char],
    letters: std::str::CharIndices<'a>,
    start: usize,
    begun: Vec<Begun>,
}

impl<'a> Finder<'a> {
    fn new(query: &'a Query, text: &'a Text, part: Range<usize>) -> Self {
        Self {
            query: &query.plain,
            letters: text.whole()[part.clone()].char_indices(),
            start: part.start,
            begun: Vec::new(),
        }
    }

    /// Goes on with a part of a letter from `from` to `end`.
    fn read(&mut self, part: char, from: (usize, bool), end: (usize, bool)) -> Option<Match> {
        let query = self.query;
        let mut found = None;
        self.begun.retain_mut(|begun| {
            if query[begun.letters] != part {
                return false;
            }
            begun.letters += 1;
            let is_whole = begun.letters == query.len();
            if is_whole {
                found = Some(Match {
                    range: begun.from..end.0,
                    is_precise: begun.is_precise && end.1,
                });
            }
            !is_whole
        });
        if query.first() == Some(&part) {
            if query.len() == 1 {
                found = Some(Match {
                    range: from.0..end.0,
                    is_precise: from.1 && end.1,
                });
            } else {
                self.begun.push(Begun {
                    from: from.0,
                    letters: 1,
                    is_precise: from.1,
                });
            }
        }
        found
    }
}

impl Iterator for Finder<'_> {
    type Item = Match;

    /// Also one that overlaps the one before.
    fn next(&mut self) -> Option<Match> {
        while let Some((at, letter)) = self.letters.next() {
            let from = self.start + at;
            let end = from + letter.len_utf8();
            if letter.is_ascii() {
                let part = letter.to_ascii_lowercase();
                if let Some(found) = self.read(part, (from, true), (end, true)) {
                    return Some(found);
                }
                continue;
            }
            let plain = normalizer()
                .normalize(letter.encode_utf8(&mut [0; 4]))
                .to_lowercase();
            let mut parts = plain.chars().enumerate().peekable();
            while let Some((index, part)) = parts.next() {
                let is_last = parts.peek().is_none();
                // CodeMirror goes on with the next letter after one that ends within a letter.
                if let Some(found) = self.read(part, (from, index == 0), (end, is_last)) {
                    return Some(found);
                }
            }
        }
        None
    }
}

/// The place so many units ahead, and not within a letter.
fn ahead_of(text: &str, place: usize, units: usize) -> usize {
    let mut left = units;
    let mut end = place;
    for letter in text[place..].chars() {
        if letter.len_utf16() > left {
            break;
        }
        left -= letter.len_utf16();
        end += letter.len_utf8();
    }
    end
}

fn back_from(text: &str, place: usize, units: usize) -> usize {
    let mut left = units;
    let mut start = place;
    for letter in text[..place].chars().rev() {
        if letter.len_utf16() > left {
            break;
        }
        left -= letter.len_utf16();
        start -= letter.len_utf8();
    }
    start
}
