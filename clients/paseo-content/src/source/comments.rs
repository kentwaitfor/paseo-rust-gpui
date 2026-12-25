//! Makes comments of code and code of comments, as CodeMirror's keys do.

use std::ops::Range;

use super::buffer::{Change, Edit, Kind, Selection, Side};
use super::text::Text;
use crate::characters::is_space;

/// So many UTF-16 units around a selection are looked at for the marks of a comment.
const SEEN: usize = 50;

/// How comments are written at a place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Comments {
    /// It goes to the end of the line.
    pub line: Option<&'static str>,
    /// It ends where the second mark is.
    pub block: Option<(&'static str, &'static str)>,
}

/// For the selected lines, with comments of single lines if the language has them.
pub fn toggle_lines(
    text: &Text,
    selection: Selection,
    at: impl Fn(usize) -> Comments,
) -> Option<Edit> {
    let range = selection.range();
    let first = text.range(text.line_at(range.start));
    let comments = at(first.start);
    if let Some(mark) = comments.line {
        return toggle_line_marks(text, selection, mark);
    }
    comments.block?;
    let mut last = text.range(text.line_at(range.end));
    if last.start > first.start && last.start == range.end {
        last = text.range(text.line_at(range.end - 1));
    }
    let start = first.start + indent(&text.whole()[first]).len();
    toggle_marks(text, selection, start..last.end, at(start).block?)
}

/// For just what is selected.
pub fn toggle_block(
    text: &Text,
    selection: Selection,
    at: impl Fn(usize) -> Comments,
) -> Option<Edit> {
    let range = selection.range();
    toggle_marks(text, selection, range.clone(), at(range.start).block?)
}

fn indent(line: &str) -> &str {
    let rest = line.trim_start_matches(is_space);
    &line[..line.len() - rest.len()]
}

fn edit(selection: Selection, changes: Vec<Change>, side: Side) -> Edit {
    Edit {
        selection: selection.moved(&changes, side),
        changes,
        kind: Kind::Other,
    }
}

fn toggle_line_marks(text: &Text, selection: Selection, mark: &str) -> Option<Edit> {
    let range = selection.range();
    let lines = text.line_at(range.start)..=text.line_at(range.end);
    let lines = lines.map(|line| text.range(line));
    // The last one is not selected if only its start is reached.
    let lines: Vec<_> = lines
        .filter(|line| range.is_empty() || range.end > line.start)
        .collect();
    let of = |line: &Range<usize>| &text.whole()[line.clone()];
    let is_empty = |line: &Range<usize>| indent(of(line)).len() == line.len();
    let is_single = lines.len() == 1;
    let has_mark = |line: &Range<usize>| of(line)[indent(of(line)).len()..].starts_with(mark);
    let mut wanted = lines.iter().filter(|line| is_single || !is_empty(line));
    if wanted.clone().any(|line| !has_mark(line)) {
        // All marks are below each other.
        let least = lines.iter().filter(|line| !is_empty(line));
        let least = least.map(|line| indent(of(line)).chars().count()).min();
        let change = |line: &Range<usize>| {
            let own = indent(of(line));
            let letter = least.and_then(|least| own.char_indices().nth(least));
            let at = line.start + letter.map_or(own.len(), |(at, _)| at);
            Change::new(at..at, format!("{mark} "))
        };
        return Some(edit(selection, wanted.map(change).collect(), Side::After));
    }
    wanted.next()?;
    let changes = lines.iter().filter(|line| has_mark(line)).map(|line| {
        let start = line.start + indent(of(line)).len();
        let end = start + mark.len();
        let space = usize::from(text.whole()[end..line.end].starts_with(' '));
        Change::new(start..end + space, "")
    });
    Some(edit(selection, changes.collect(), Side::Before))
}

fn toggle_marks(
    text: &Text,
    selection: Selection,
    range: Range<usize>,
    marks: (&str, &str),
) -> Option<Edit> {
    let (open, close) = marks;
    let changes = match commented(text.whole(), range.clone(), marks) {
        // They can have a space in common.
        Some((first, second)) => {
            let second = second.start.max(first.end)..second.end;
            vec![Change::new(first, ""), Change::new(second, "")]
        }
        None if range.is_empty() => vec![Change::new(range, format!("{open}  {close}"))],
        None => vec![
            Change::new(range.start..range.start, format!("{open} ")),
            Change::new(range.end..range.end, format!(" {close}")),
        ],
    };
    Some(edit(selection, changes, Side::Before))
}

/// The marks around a part of the text or at its ends, each with a space inside.
fn commented(
    text: &str,
    range: Range<usize>,
    (open, close): (&str, &str),
) -> Option<(Range<usize>, Range<usize>)> {
    let before = last(&text[..range.start]).trim_end_matches(is_space);
    let after = first(&text[range.end..]);
    let after = &after[indent(after).len()..];
    if before.ends_with(open) && after.starts_with(close) {
        let before = range.start - (last(&text[..range.start]).len() - before.len());
        let after = range.end + (first(&text[range.end..]).len() - after.len());
        let opened = text[before..range.start].chars().next();
        let closed = text[range.end..after].chars().next_back();
        let [opened, closed] = [opened, closed].map(|space| space.map_or(0, char::len_utf8));
        return Some((
            before - open.len()..before + opened,
            after - closed..after + close.len(),
        ));
    }
    let inside = &text[range.clone()];
    let is_short = inside.encode_utf16().count() <= 2 * SEEN;
    let (head, tail) = match is_short {
        true => (inside, inside),
        false => (first(inside), last(inside)),
    };
    let (start, end) = (indent(head).len(), tail.trim_end_matches(is_space));
    let after = head[start..].strip_prefix(open)?;
    let before = end.strip_suffix(close)?;
    let space = |letter: Option<char>| {
        let space = letter.filter(|letter| is_space(*letter));
        space.map_or(0, char::len_utf8)
    };
    let start = range.start + start;
    let end = range.end - (tail.len() - end.len());
    Some((
        start..start + open.len() + space(after.chars().next()),
        end - close.len() - space(before.chars().next_back())..end,
    ))
}

/// The letters in the first [`SEEN`] units.
fn first(text: &str) -> &str {
    let mut units = 0;
    let end = text.char_indices().find(|(_, letter)| {
        units += letter.len_utf16();
        units > SEEN
    });
    &text[..end.map_or(text.len(), |(at, _)| at)]
}

/// The letters in the last [`SEEN`] units.
fn last(text: &str) -> &str {
    let mut units = 0;
    let start = text.char_indices().rev().find(|(_, letter)| {
        units += letter.len_utf16();
        units > SEEN
    });
    &text[start.map_or(0, |(at, letter)| at + letter.len_utf8())..]
}
