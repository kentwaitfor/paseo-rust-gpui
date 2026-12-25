//! Finds what changed between two texts.

use std::ops::Range;

use super::sequence::{Change, Part, changes};
use super::{Kind, Line, lines};

const MOST_CHANGED_LINES: usize = 256;
const MOST_CHANGED_WORDS: usize = 64;
/// In UTF-16 units, for a line before and after its change.
const LONGEST_FOR_WORDS: usize = 1024;
/// In a longer text, lines far from a change are left out.
const LONGEST_WHOLE: usize = 128;
const AROUND: usize = 3;
/// How much to show of each text if too much changed.
const MOST_REPLACED: usize = 32;

pub fn compare(before: &str, after: &str) -> Vec<Line> {
    let (before, after) = (lines(before), lines(after));
    let is_long = before.len().max(after.len()) > LONGEST_WHOLE;
    // What is the same at both ends stays there, also if a changed line is one of several equal ones.
    let same = |pairs: &mut dyn Iterator<Item = (&String, &String)>| {
        pairs.take_while(|(before, after)| before == after).count()
    };
    let start = same(&mut before.iter().zip(&after));
    let end = same(
        &mut before[start..]
            .iter()
            .rev()
            .zip(after[start..].iter().rev()),
    );
    let (leading, rest) = before.split_at(start);
    let (before, trailing) = rest.split_at(rest.len() - end);
    let after = &after[start..after.len() - end];
    if is_long && before.is_empty() && after.is_empty() {
        return Vec::new();
    }

    let context = |lines: &[String], after_change, before_change| {
        if is_long {
            shortened(lines, after_change, before_change)
        } else {
            signed(Kind::Context, lines)
        }
    };
    let mut found = context(leading, false, true);
    let Some(parts) = changes(before, after, MOST_CHANGED_LINES) else {
        let first = |lines: &[String]| lines.len().min(MOST_REPLACED);
        found.extend(signed(Kind::Removed, &before[..first(before)]));
        found.extend(signed(Kind::Added, &after[..first(after)]));
        found.push(omitted());
        return found;
    };
    let mut changed: Vec<Line> = parts
        .into_iter()
        .flat_map(|Part { change, range }| match change {
            Change::Removed => signed(Kind::Removed, &before[range]),
            Change::Added => signed(Kind::Added, &after[range]),
            Change::None => context(&after[range], true, true),
        })
        .collect();
    for at in 1..changed.len() {
        let (before, after) = changed.split_at_mut(at);
        mark_words(&mut before[at - 1], &mut after[0]);
    }
    found.extend(changed);
    found.extend(context(trailing, true, false));
    found
}

fn signed(kind: Kind, lines: &[String]) -> Vec<Line> {
    let line = |line| Line::new(kind, format!("{}{line}", kind.sign()));
    lines.iter().map(line).collect()
}

fn omitted() -> Line {
    Line::new(Kind::Header, "…".to_owned())
}

/// Only the lines next to a change.
fn shortened(lines: &[String], after_change: bool, before_change: bool) -> Vec<Line> {
    let around = |is_there| if is_there { AROUND } else { 0 };
    let (first, last) = (around(after_change), around(before_change));
    if lines.len() <= first + last {
        return signed(Kind::Context, lines);
    }
    let mut shown = signed(Kind::Context, &lines[..first]);
    shown.push(omitted());
    shown.extend(signed(Kind::Context, &lines[lines.len() - last..]));
    shown
}

/// Marks what changed in a line that another one took the place of.
fn mark_words(before: &mut Line, after: &mut Line) {
    if (before.kind, after.kind) != (Kind::Removed, Kind::Added) {
        return;
    }
    let length = |line: &Line| line.text.encode_utf16().count();
    if length(before) + length(after) > LONGEST_FOR_WORDS {
        return;
    }
    let (old, new) = (words(&before.text[1..]), words(&after.text[1..]));
    let Some(parts) = changes(&old, &new, MOST_CHANGED_WORDS) else {
        return;
    };
    let place = |words: &[&str], range: Range<usize>| {
        let length = |words: &[&str]| words.iter().map(|word| word.len()).sum::<usize>();
        let start = 1 + length(&words[..range.start]);
        start..start + length(&words[range])
    };
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    for Part { change, range } in parts {
        match change {
            Change::Removed => removed.push(place(&old, range)),
            Change::Added => added.push(place(&new, range)),
            Change::None => {}
        }
    }
    (before.changed, after.changed) = (removed, added);
}

/// Splits a text where words start and end.
fn words(text: &str) -> Vec<&str> {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut words = Vec::new();
    let mut start = 0;
    let letters = text.char_indices().zip(text.chars().skip(1));
    for ((at, letter), next) in letters {
        if is_word(letter) != is_word(next) {
            let end = at + letter.len_utf8();
            words.push(&text[start..end]);
            start = end;
        }
    }
    if start < text.len() {
        words.push(&text[start..]);
    }
    words
}
