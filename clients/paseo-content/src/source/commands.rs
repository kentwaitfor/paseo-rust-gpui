//! What the keys of CodeMirror do with a text, as far as that does not depend on how it is drawn.

use std::collections::HashMap;
use std::ops::Range;

use super::buffer::{Change, Edit, Kind, Selection, Side, moved};
use super::text::Text;
use crate::characters::is_space;
use crate::diff::clusters::{self, Category, category};

/// What a line is indented by.
const UNIT: usize = 2;
const TAB: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Back,
    Ahead,
}

use Direction::{Ahead, Back};

impl Direction {
    pub const fn other(self) -> Self {
        match self {
            Back => Ahead,
            Ahead => Back,
        }
    }
}

/// The letter beside a place in its line. `None` at the end of the line.
fn beside(line: &str, at: usize, direction: Direction) -> Option<Range<usize>> {
    match direction {
        Ahead if at < line.len() => Some(at..clusters::next(line, at)),
        Back if at > 0 => Some(clusters::before(line, at)..at),
        _ => None,
    }
}

/// The letter beside a place, which can also be the break of a line.
fn letter(text: &Text, at: usize, direction: Direction) -> Option<Range<usize>> {
    let line = text.range(text.line_at(at));
    if let Some(part) = beside(&text.whole()[line.clone()], at - line.start, direction) {
        return Some(line.start + part.start..line.start + part.end);
    }
    match direction {
        Ahead => (at < text.whole().len()).then(|| at..at + 1),
        Back => at.checked_sub(1).map(|before| before..at),
    }
}

fn far_end(part: &Range<usize>, direction: Direction) -> usize {
    match direction {
        Back => part.start,
        Ahead => part.end,
    }
}

pub fn beside_letter(text: &Text, at: usize, direction: Direction) -> usize {
    letter(text, at, direction).map_or(at, |part| far_end(&part, direction))
}

/// Goes over spaces, and then over a word, or over signs that stand together.
pub fn beside_word(text: &Text, at: usize, direction: Direction) -> usize {
    let (mut at, mut kind) = (at, Category::Space);
    while let Some(part) = letter(text, at, direction) {
        let next = category(&text.whole()[part.clone()]);
        if kind == Category::Space {
            kind = next;
        }
        if next != kind {
            break;
        }
        at = far_end(&part, direction);
    }
    at
}

/// The start of a line, after its spaces, or before them if the caret is there already.
pub fn line_start(text: &Text, line: usize, at: usize) -> usize {
    let range = text.range(line);
    let start = range.start + indent(text.line(line)).len();
    if start == at { range.start } else { start }
}

/// Deletes what is selected, or else up to a place.
pub fn delete(selection: Selection, to: usize) -> Option<Edit> {
    let range = if selection.is_empty() {
        selection.head.min(to)..selection.head.max(to)
    } else {
        selection.range()
    };
    (!range.is_empty()).then(|| Edit {
        selection: Selection::at(range.start),
        changes: vec![Change::new(range, "")],
        kind: Kind::Typing,
    })
}

/// Up to where Backspace deletes: a letter, or what a line is indented by.
pub fn backspace(text: &Text, at: usize) -> usize {
    let line = text.range(text.line_at(at));
    let before = &text.whole()[line.start..at];
    if before.is_empty() || before.len() >= 200 || !before.bytes().all(is_blank) {
        return match clusters::before_mark(before, before.len()) {
            Some(place) => line.start + place,
            None => at.saturating_sub(1),
        };
    }
    if before.ends_with('\t') {
        return at - 1;
    }
    let drop = match column(before) % UNIT {
        0 => UNIT,
        rest => rest,
    };
    let spaces = before.bytes().rev().take(drop);
    at - spaces.take_while(|byte| *byte == b' ').count()
}

/// Up to where a word is deleted. It keeps spaces before a word, if there is more than one.
pub fn word_to_delete(text: &Text, at: usize, direction: Direction) -> usize {
    let line = text.range(text.line_at(at));
    let content = &text.whole()[line.clone()];
    let start = at - line.start;
    let (mut end, mut kind) = (start, None);
    while let Some(part) = beside(content, end, direction) {
        let letter = &content[part.clone()];
        let next = category(letter);
        if kind.is_some_and(|kind| kind != next) {
            break;
        }
        if letter != " " || end != start {
            kind = Some(next);
        }
        end = far_end(&part, direction);
    }
    if end == start {
        return beside_letter(text, at, direction);
    }
    line.start + end
}

/// Up to where the rest of a line is deleted, or its break.
pub fn rest_to_delete(text: &Text, at: usize) -> usize {
    let end = text.range(text.line_at(at)).end;
    if at < end {
        end
    } else {
        text.whole().len().min(at + 1)
    }
}

/// How far a line is indented: as wide as a part of the text, and so many steps more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indent {
    pub like: Range<usize>,
    pub steps: usize,
}

impl Indent {
    fn spaces(&self, text: &Text) -> String {
        spaces(column(&text.whole()[self.like.clone()]) + self.steps * UNIT)
    }
}

/// What the language says about a new line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Broken {
    /// Without it, the line is as the one before.
    pub indent: Option<Indent>,
    /// The caret is in a pair of brackets with nothing else in it. The closing one goes in a line of its own.
    pub between: Option<Range<usize>>,
}

pub fn break_line(text: &Text, selection: Selection, broken: Broken) -> Edit {
    write_break(text, selection.range(), selection.range(), broken)
}

/// Where a line starts that is added below the selected ones.
pub fn below(text: &Text, selection: Selection) -> usize {
    text.range(text.line_at(selection.range().end)).end
}

/// Starts a line below this one.
pub fn add_line(text: &Text, selection: Selection, indent: Option<Indent>) -> Edit {
    let end = below(text, selection);
    let broken = Broken {
        indent,
        between: None,
    };
    write_break(text, selection.range(), end..end, broken)
}

/// Indents the line of the caret anew.
pub fn indent_anew(text: &Text, selection: Selection, indent: Indent) -> Option<Edit> {
    let line = text.range(text.line_at(selection.head));
    let (now, wanted) = (
        self::indent(&text.whole()[line.clone()]),
        indent.spaces(text),
    );
    let changes = vec![Change::new(line.start..line.start + now.len(), &*wanted)];
    (now != wanted).then(|| Edit {
        selection: selection.moved(&changes, Side::Before),
        changes,
        kind: Kind::Along,
    })
}

/// Indents the selected lines anew. `indent` tells how far the line that starts at a place is indented, if that is known.
pub fn indent_lines(
    text: &Text,
    selection: Selection,
    mut indent: impl FnMut(usize) -> Option<Indent>,
) -> Option<Edit> {
    // Lines go by those above, as these are by then.
    let mut wanted = HashMap::new();
    by_line(text, selection, Kind::Other, |line| {
        let whole = text.whole();
        let Indent { like, steps } = indent(line.start)?;
        let mut width = column(&whole[like.clone()]);
        let above = text.line_at(like.start);
        if let Some(wanted) = wanted.get(&above).filter(|_| like != (0..0)) {
            width = (width + wanted).saturating_sub(column(self::indent(text.line(above))));
        }
        width += steps * UNIT;
        let content = &whole[line.clone()];
        let now = self::indent(content);
        if now.len() == content.len() {
            width = 0;
        }
        let end = line.start + now.len();
        if now == spaces(width) && selection.range().start >= end {
            return None;
        }
        wanted.insert(text.line_at(line.start), width);
        Some(Change::new(line.start..end, spaces(width)))
    })
}

fn write_break(
    text: &Text,
    selected: Range<usize>,
    mut range: Range<usize>,
    Broken { indent, between }: Broken,
) -> Edit {
    let whole = text.whole();
    let line = text.range(text.line_at(selected.start));
    let above = |place| self::indent(text.line(text.line_at(place)));
    let indent = indent.map(|indent| indent.spaces(text));
    let indent = indent.unwrap_or_else(|| spaces(column(above(range.start))));
    let mut added = format!("\n{indent}");
    if let Some(between) = between {
        let caret = between.start + added.len();
        let before = above(line.start).len().min(selected.start - line.start);
        added += "\n";
        added += &spaces(column(&whole[line.start..line.start + before]));
        return Edit {
            selection: Selection::at(caret),
            changes: vec![Change::new(between, added)],
            kind: Kind::Other,
        };
    }
    // Spaces around the break go.
    if range.end < line.end {
        range.end += self::indent(&whole[range.end..line.end]).len();
    }
    // It looks at so much of the line, not only at what is before the caret.
    let mut units = whole[..range.start].encode_utf16().count();
    let mut seen = whole[line.clone()].chars().take_while(|letter| {
        let is_seen = units > 0;
        units = units.saturating_sub(letter.len_utf16());
        is_seen
    });
    let is_near = line.start < range.start && range.start < line.start + 100;
    if is_near && seen.all(is_space) {
        range.start = line.start;
    }
    Edit {
        selection: Selection::at(range.start + added.len()),
        changes: vec![Change::new(range, added)],
        kind: Kind::Other,
    }
}

/// Breaks the line behind the caret.
pub fn split_line(selection: Selection) -> Edit {
    let range = selection.range();
    Edit {
        selection: Selection::at(range.start),
        changes: vec![Change::new(range, "\n")],
        kind: Kind::Other,
    }
}

/// Changes the letters before and after the caret for each other.
pub fn swap_letters(text: &Text, selection: Selection) -> Option<Edit> {
    let at = selection.head;
    if !selection.is_empty() {
        return None;
    }
    let (before, after) = (letter(text, at, Back)?, letter(text, at, Ahead)?);
    let whole = text.whole();
    let added = format!("{}{}", &whole[after.clone()], &whole[before.clone()]);
    Some(Edit {
        selection: Selection::at(after.end),
        changes: vec![Change::new(before.start..after.end, added)],
        kind: Kind::Other,
    })
}

pub fn indent_more(text: &Text, selection: Selection) -> Option<Edit> {
    let change = |line: Range<usize>| Some(Change::new(line.start..line.start, spaces(UNIT)));
    by_line(text, selection, Kind::Other, change)
}

pub fn indent_less(text: &Text, selection: Selection) -> Option<Edit> {
    by_line(text, selection, Kind::Typing, |line| {
        let now = indent(&text.whole()[line.clone()]);
        let wanted = spaces(column(now).saturating_sub(UNIT));
        let same = now.bytes().zip(wanted.bytes()).take_while(|(a, b)| a == b);
        let same = same.count();
        let range = line.start + same..line.start + now.len();
        (!now.is_empty()).then(|| Change::new(range, &wanted[same..]))
    })
}

fn by_line(
    text: &Text,
    selection: Selection,
    kind: Kind,
    change: impl FnMut(Range<usize>) -> Option<Change>,
) -> Option<Edit> {
    let changes: Vec<_> = lines(text, selection)
        .map(|line| text.range(line))
        .filter_map(change)
        .collect();
    let place = |at| moved(at, &changes, Side::After);
    let selection = Selection {
        anchor: place(selection.anchor),
        head: place(selection.head),
    };
    (!changes.is_empty()).then_some(Edit {
        selection,
        changes,
        kind,
    })
}

/// The lines that are selected. The last one is not if only its start is reached.
fn lines(text: &Text, selection: Selection) -> std::ops::RangeInclusive<usize> {
    let range = selection.range();
    let (first, last) = (text.line_at(range.start), text.line_at(range.end));
    if !range.is_empty() && text.range(last).start == range.end {
        return first..=last - 1;
    }
    first..=last
}

/// The selected lines as a whole, without the break after them.
fn block(text: &Text, selection: Selection) -> Range<usize> {
    let lines = lines(text, selection);
    text.range(*lines.start()).start..text.range(*lines.end()).end
}

pub fn select_line(text: &Text, selection: Selection) -> Selection {
    let block = block(text, selection);
    Selection {
        anchor: block.start,
        head: text.whole().len().min(block.end + 1),
    }
}

/// The word that a place is in or beside.
pub fn word(text: &Text, at: usize) -> Selection {
    let line = text.range(text.line_at(at));
    let content = &text.whole()[line.clone()];
    let edge = |direction| {
        let mut to = at - line.start;
        while let Some(part) = beside(content, to, direction)
            && category(&content[part.clone()]) == Category::Word
        {
            to = far_end(&part, direction);
        }
        line.start + to
    };
    Selection {
        anchor: edge(Back),
        head: edge(Ahead),
    }
}

/// Where the text that is selected is next, from the start again after the end. A whole word is only looked for among
/// whole words.
pub fn next_like(text: &Text, selection: Selection) -> Option<Range<usize>> {
    let (whole, range) = (text.whole(), selection.range());
    let wanted = whole.get(range.clone()).filter(|text| !text.is_empty())?;
    let is_word = word(text, selection.head).range() == range;
    let places = |from: usize| {
        let found = whole[from..].match_indices(wanted);
        found.map(move |(at, _)| from + at..from + at + wanted.len())
    };
    let mut all = places(range.end).chain(places(0).take_while(|found| found.start < range.start));
    all.find(|found| !is_word || word(text, found.start).range() == *found)
}

pub fn move_lines(text: &Text, selection: Selection, direction: Direction) -> Option<Edit> {
    let block = block(text, selection);
    let whole = text.whole();
    let (changes, by) = match direction {
        Ahead => {
            let next =
                (block.end < whole.len()).then(|| text.range(text.line_at(block.end + 1)))?;
            let line = format!("{}\n", &whole[next.clone()]);
            let by = line.len() as isize;
            let above = Change::new(block.start..block.start, line);
            (vec![above, Change::new(block.end..next.end, "")], by)
        }
        Back => {
            let before = text.range(text.line_at(block.start.checked_sub(1)?));
            let line = format!("\n{}", &whole[before.clone()]);
            let by = -(line.len() as isize);
            let below = Change::new(block.end..block.end, line);
            (vec![Change::new(before.start..block.start, ""), below], by)
        }
    };
    let place = |at: usize| at.saturating_add_signed(by).min(whole.len());
    Some(Edit {
        changes,
        selection: Selection {
            anchor: place(selection.anchor),
            head: place(selection.head),
        },
        kind: Kind::Other,
    })
}

/// Writes the selected lines once more, and stays in the ones below or above.
pub fn copy_lines(text: &Text, selection: Selection, stays: Direction) -> Edit {
    let block = block(text, selection);
    let lines = &text.whole()[block.clone()];
    let (change, side) = match stays {
        Ahead => {
            let above = Change::new(block.start..block.start, format!("{lines}\n"));
            (above, Side::After)
        }
        Back => {
            let below = Change::new(block.end..block.end, format!("\n{lines}"));
            (below, Side::Before)
        }
    };
    let changes = vec![change];
    Edit {
        selection: selection.moved(&changes, side),
        changes,
        kind: Kind::Other,
    }
}

/// Deletes the selected lines. `below` is the place under the caret.
pub fn delete_lines(text: &Text, selection: Selection, below: usize) -> Option<Edit> {
    let mut block = block(text, selection);
    if block.start > 0 {
        block.start -= 1;
    } else if block.end < text.whole().len() {
        block.end += 1;
    }
    let changes = vec![Change::new(block, "")];
    (!changes[0].range.is_empty()).then(|| Edit {
        selection: Selection::at(moved(below, &changes, Side::After)),
        changes,
        kind: Kind::Typing,
    })
}

/// What copying takes: what is selected, or else the line.
pub fn copied(text: &Text, selection: Selection) -> Copied {
    if !selection.is_empty() {
        let range = selection.range();
        return Copied {
            text: text.whole()[range.clone()].to_owned(),
            range,
            is_line: false,
        };
    }
    let line = text.line_at(selection.head);
    let range = text.range(line);
    Copied {
        text: text.line(line).to_owned(),
        range: range.start..text.next_start(line),
        is_line: true,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copied {
    pub text: String,
    /// What cutting deletes.
    pub range: Range<usize>,
    /// It was a line without being selected. It is pasted above another one.
    pub is_line: bool,
}

pub fn cut(selection: Selection, copied: &Copied) -> Edit {
    let changes = vec![Change::new(copied.range.clone(), "")];
    Edit {
        selection: selection.moved(&changes, Side::After),
        changes,
        kind: Kind::Typing,
    }
}

pub fn paste(text: &Text, selection: Selection, pasted: &str, is_line: bool) -> Edit {
    if is_line && selection.is_empty() {
        let start = text.range(text.line_at(selection.head)).start;
        let changes = vec![Change::new(start..start, format!("{pasted}\n"))];
        return Edit {
            selection: selection.moved(&changes, Side::After),
            changes,
            kind: Kind::Other,
        };
    }
    let range = selection.range();
    Edit {
        selection: Selection::at(range.start + pasted.len()),
        changes: vec![Change::new(range, pasted)],
        kind: Kind::Other,
    }
}

const fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches(is_space).len()]
}

fn spaces(count: usize) -> String {
    " ".repeat(count)
}

/// How many letters wide it is, with tabs.
fn column(text: &str) -> usize {
    let (mut at, mut column) = (0, 0);
    while at < text.len() {
        column += if text[at..].starts_with('\t') {
            TAB - column % TAB
        } else {
            1
        };
        at = clusters::next(text, at);
    }
    column
}
