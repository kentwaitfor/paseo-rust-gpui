//! Selecting text with the mouse. Written after the selection service of xterm.js.

use std::ops::Range;

use crate::engine::Engine;
use crate::screen::{Cell, Row, Text, Width};

/// A place between two cells: before `column`, which can be the number of columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    /// Counted as by the [`Engine`].
    pub row: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Unit {
    #[default]
    Characters,
    Words,
    Lines,
    /// A rectangle.
    Columns,
}

/// How a press of the button begins to select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Begin {
    /// With the number of clicks up to now: characters, words, lines.
    Clicks(usize),
    Columns,
    /// Moves the end of what is selected.
    Extend,
}

#[derive(Debug, Clone, Default)]
pub struct Selection {
    start: Option<Point>,
    end: Option<Point>,
    /// How many cells from the start on stay selected, wherever the mouse goes.
    least: usize,
    unit: Unit,
    everything: bool,
    dragging: bool,
    /// How many rows to scroll at a time while the mouse is outside.
    speed: isize,
}

const SEPARATORS: &str = " ()[]{}',\"`";

impl Selection {
    pub fn clear(&mut self) {
        *self = Self {
            unit: self.unit,
            ..Self::default()
        };
    }

    pub fn select_all(&mut self) {
        self.everything = true;
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn press(&mut self, engine: &impl Engine, at: Point, begin: Begin) {
        self.speed = 0;
        self.dragging = true;
        match begin {
            Begin::Extend => {
                if self.start.is_some() {
                    self.end = Some(at);
                }
            }
            Begin::Clicks(1) | Begin::Columns => {
                *self = Self {
                    start: Some(after_wide(engine, at)),
                    unit: if begin == Begin::Columns {
                        Unit::Columns
                    } else {
                        Unit::Characters
                    },
                    dragging: true,
                    ..Self::default()
                };
            }
            Begin::Clicks(2) => {
                self.select_word(engine, at, true);
                self.unit = Unit::Words;
            }
            Begin::Clicks(3) => {
                self.unit = Unit::Lines;
                let rows = line(engine, at.row);
                self.least = rows.len() * columns(engine);
                self.start = Some(Point {
                    row: rows.start,
                    column: 0,
                });
                self.end = None;
            }
            Begin::Clicks(_) => {}
        }
    }

    /// The word under a right click, unless it is on what is selected already.
    pub fn press_right(&mut self, engine: &impl Engine, at: Point) {
        let on_it = self
            .range(engine)
            .is_some_and(|(start, end)| start <= at && at < end);
        if !on_it {
            self.select_word(engine, at, false);
        }
    }

    /// `speed` is how fast to scroll, from [`crate::scrolling::speed_outside`].
    pub fn drag(&mut self, engine: &impl Engine, at: Point, speed: isize) {
        let Some(start) = self.start.filter(|_| self.dragging) else {
            return;
        };
        let columns = columns(engine);
        let mut end = at;
        match self.unit {
            Unit::Lines => end.column = if end.row < start.row { 0 } else { columns },
            Unit::Words => end = to_word(engine, start, at),
            Unit::Characters | Unit::Columns => {}
        }
        self.speed = speed;
        if self.unit != Unit::Columns && speed != 0 {
            end.column = if speed > 0 { columns } else { 0 };
        }
        self.end = Some(after_wide(engine, end));
    }

    /// How many rows to scroll now. Then the selection goes on in the rows in view.
    pub fn scrolls(&self) -> Option<isize> {
        let drags = self.dragging && self.start.is_some() && self.end.is_some();
        (drags && self.speed != 0).then_some(self.speed)
    }

    /// The rows in view, after they were scrolled as [`Self::scrolls`] said.
    pub fn scrolled(&mut self, engine: &impl Engine, view: Range<usize>) {
        let Some(end) = &mut self.end else {
            return;
        };
        let down = self.speed > 0;
        end.row = if down { view.end - 1 } else { view.start };
        if self.unit != Unit::Columns {
            end.column = if down { columns(engine) } else { 0 };
        }
    }

    pub fn release(&mut self) {
        self.dragging = false;
    }

    /// The first rows are gone.
    pub fn forget(&mut self, rows: usize) {
        let earlier = |point: Point| {
            let row = point.row.checked_sub(rows)?;
            Some(Point { row, ..point })
        };
        if self.end.is_some_and(|end| earlier(end).is_none()) {
            self.clear();
        }
        self.end = self.end.and_then(earlier);
        self.start = self
            .start
            .map(|start| earlier(start).unwrap_or(Point { row: 0, column: 0 }));
    }

    pub fn is_empty(&self, engine: &impl Engine) -> bool {
        self.range(engine).is_none_or(|(start, end)| start == end)
    }

    /// What is selected in each row in view.
    pub fn in_view(&self, engine: &impl Engine, view: Range<usize>) -> Vec<Range<usize>> {
        let Some((start, end)) = self.range(engine) else {
            return vec![];
        };
        let all = columns(engine);
        view.map(|row| {
            if row < start.row || row > end.row {
                return 0..0;
            }
            if self.unit == Unit::Columns {
                return start.column.min(end.column)..start.column.max(end.column);
            }
            let from = if row == start.row { start.column } else { 0 };
            let to = if row == end.row { end.column } else { all };
            from..to
        })
        .collect()
    }

    /// Lines that were too long for a row are whole again.
    pub fn text(&self, engine: &impl Engine) -> String {
        let Some((start, end)) = self.range(engine).filter(|(start, end)| start != end) else {
            return String::new();
        };
        let rectangle = self.unit == Unit::Columns;
        if rectangle && start.column == end.column {
            return String::new();
        }
        let rows = start.row..end.row + 1;
        let mut text = String::new();
        for (row, columns) in rows.clone().zip(self.in_view(engine, rows)) {
            let content = engine.row(row).unwrap_or_default();
            if row > start.row && (rectangle || !content.continues) {
                text.push('\n');
            }
            let last = columns.end.min(written(&content));
            text.push_str(&content.text(columns.start..last));
        }
        text.replace('\u{a0}', " ")
    }

    fn range(&self, engine: &impl Engine) -> Option<(Point, Point)> {
        let columns = columns(engine);
        if self.everything {
            let row = engine.history() + engine.size().rows() as usize - 1;
            return Some((
                Point { row: 0, column: 0 },
                Point {
                    row,
                    column: columns,
                },
            ));
        }
        let start = self.start?;
        let least = start.column + self.least;
        let whole = Point {
            row: start.row + least / columns,
            column: least % columns,
        };
        let Some(end) = self.end.filter(|end| *end >= start) else {
            let whole = match least {
                0 => start,
                // It ends in the row that it fills.
                _ if whole.column == 0 => Point {
                    row: whole.row - 1,
                    column: columns,
                },
                _ => whole,
            };
            return Some((self.end.unwrap_or(start), whole));
        };
        if self.least > 0 && end.row == start.row {
            if least > columns {
                return Some((start, whole));
            }
            let column = end.column.max(least);
            return Some((start, Point { column, ..end }));
        }
        Some((start, end))
    }

    fn select_word(&mut self, engine: &impl Engine, at: Point, blank: bool) {
        self.end = None;
        if let Some(word) = Word::at(engine, at, blank) {
            self.start = Some(word.start);
            self.least = word.cells;
        }
    }
}

/// Where a selection ends that goes on by words.
fn to_word(engine: &impl Engine, start: Point, at: Point) -> Point {
    let Some(word) = Word::at(engine, at, true) else {
        return at;
    };
    if at < start {
        return word.start;
    }
    let mut end = word.start;
    end.column += word.cells;
    while end.column > columns(engine) {
        end.column -= columns(engine);
        end.row += 1;
    }
    end
}

struct Word {
    start: Point,
    cells: usize,
}

impl Word {
    /// `blank` if spaces count as a word.
    fn at(engine: &impl Engine, at: Point, blank: bool) -> Option<Self> {
        let (mut column, cells) = word_at(engine, at, blank, true, true)?;
        let mut row = at.row;
        // It can begin in a row above.
        while column < 0 {
            column += columns(engine) as isize;
            row = row.checked_sub(1)?;
        }
        Some(Self {
            start: Point {
                row,
                column: column as usize,
            },
            cells: cells.max(0) as usize,
        })
    }
}

/// The column where the word, or the spaces, at a place begin, and how many cells they take. The
/// column is below zero if that is in a row above.
///
/// This goes step by step as in xterm.js, which walks through the cells and through the text at
/// the same time. For wide characters that JavaScript needs more than one unit for, such as most
/// emoji, it miscounts, and then its words end too early or too late.
fn word_at(
    engine: &impl Engine,
    at: Point,
    blank: bool,
    above: bool,
    below: bool,
) -> Option<(isize, isize)> {
    let columns = columns(engine);
    if at.column >= columns {
        return None;
    }
    let row = engine.row(at.row)?;
    let units = |column: usize| cell(&row, column).map_or(0, |cell| units(&cell.text));
    let is_wide = |column| cell(&row, column).is_some_and(|cell| cell.width == Width::Wide);
    // What is not there counts as the rest of a wide character.
    let is_rest = |column| column >= columns || is_rest(&row, column);
    let separates = |column: usize| {
        !is_rest(column)
            && cell(&row, column).is_none_or(|cell| match &cell.text {
                Text::Empty => true,
                Text::One(one) => SEPARATORS.contains(*one),
                Text::Many(all) => SEPARATORS.contains(&**all),
            })
    };
    let line: Vec<u16> = (0..columns)
        .filter(|column| !is_rest(*column))
        .flat_map(|column| match cell(&row, column).map(|cell| &cell.text) {
            None | Some(Text::Empty) => vec![u16::from(b' ')],
            Some(Text::One(one)) => one.encode_utf16(&mut [0; 2]).to_vec(),
            Some(Text::Many(all)) => all.encode_utf16().collect(),
        })
        .collect();
    let is_blank = |unit: usize| line.get(unit) == Some(&u16::from(b' '));

    // Where the clicked character is in the text.
    let mut first = at.column;
    for column in 0..=at.column {
        if is_rest(column) {
            first -= 1;
        } else if units(column) > 1 && column != at.column {
            first += units(column) - 1;
        }
    }
    let mut last = first;
    let shift = at.column as isize - first as isize;
    // Wide characters, and the units after the first of a character.
    let (mut wide_left, mut wide_right, mut more_left, mut more_right) = (0, 0, 0, 0);
    if is_blank(first) {
        while first > 0 && is_blank(first - 1) {
            first -= 1;
        }
        while is_blank(last + 1) {
            last += 1;
        }
    } else {
        let (mut left, mut right) = (at.column, at.column);
        if is_rest(left) {
            wide_left += 1;
            left -= 1;
        }
        if is_wide(right) {
            wide_right += 1;
            right += 1;
        }
        let more = units(right).saturating_sub(1);
        more_right += more;
        last += more;
        while left > 0 && first > 0 && !separates(left - 1) {
            let more = units(left - 1).saturating_sub(1);
            if is_rest(left - 1) {
                wide_left += 1;
                left -= 1;
            } else {
                more_left += more;
                first = first.saturating_sub(more);
            }
            first = first.saturating_sub(1);
            left = left.saturating_sub(1);
        }
        while right < columns && last + 1 < line.len() && !separates(right + 1) {
            let more = units(right + 1).saturating_sub(1);
            if is_wide(right + 1) {
                wide_right += 1;
                right += 1;
            } else {
                more_right += more;
                last += more;
            }
            last += 1;
            right += 1;
        }
    }
    let end = (last + 1).min(line.len());
    if !blank
        && String::from_utf16_lossy(&line[first.min(end)..end])
            .trim()
            .is_empty()
    {
        return None;
    }
    let [wide_left, wide_right, more_left, more_right] =
        [wide_left, wide_right, more_left, more_right].map(|count: usize| count as isize);
    let mut start = first as isize + shift - wide_left + more_left;
    let cells = (last + 1 - first) as isize + wide_left + wide_right - more_left - more_right;
    let mut cells = cells.min(columns as isize);

    let last_column = columns - 1;
    if above && start == 0 && row.continues && !is_space(&row, 0) && at.row > 0 {
        let before = Point {
            row: at.row - 1,
            column: last_column,
        };
        let goes_on = engine
            .row(before.row)
            .is_some_and(|row| !is_space(&row, last_column));
        let word = goes_on.then(|| word_at(engine, before, false, true, false));
        if let Some((from, _)) = word.flatten() {
            let more = columns as isize - from;
            start -= more;
            cells += more;
        }
    }
    if below && start + cells == columns as isize && !is_space(&row, last_column) {
        let after = Point {
            row: at.row + 1,
            column: 0,
        };
        let goes_on = engine
            .row(after.row)
            .is_some_and(|row| row.continues && !is_space(&row, 0));
        let word = goes_on.then(|| word_at(engine, after, false, false, true));
        if let Some((_, more)) = word.flatten() {
            cells += more;
        }
    }
    Some((start, cells))
}

/// How long JavaScript says that a text is.
fn units(text: &Text) -> usize {
    match text {
        Text::Empty => 0,
        Text::One(one) => one.len_utf16(),
        Text::Many(all) => all.encode_utf16().count(),
    }
}

/// The rows that one line takes.
fn line(engine: &impl Engine, row: usize) -> Range<usize> {
    let continues = |row| engine.row(row).is_some_and(|row| row.continues);
    let (mut first, mut last) = (row, row);
    while first > 0 && continues(first) {
        first -= 1;
    }
    while continues(last + 1) {
        last += 1;
    }
    first..last + 1
}

/// A wide character is selected as a whole.
fn after_wide(engine: &impl Engine, mut at: Point) -> Point {
    if engine
        .row(at.row)
        .is_some_and(|row| is_rest(&row, at.column))
    {
        at.column += 1;
    }
    at
}

fn columns(engine: &impl Engine) -> usize {
    engine.size().columns() as usize
}

fn cell(row: &Row, column: usize) -> Option<&Cell> {
    row.cells.get(column)
}

fn is_rest(row: &Row, column: usize) -> bool {
    cell(row, column).is_some_and(|cell| cell.width == Width::Rest)
}

/// Not if nothing was written there, as in xterm.js.
fn is_space(row: &Row, column: usize) -> bool {
    cell(row, column).is_some_and(|cell| cell.text == Text::One(' '))
}

/// The column after the last character.
fn written(row: &Row) -> usize {
    let last = row.cells.iter().rposition(|cell| cell.text != Text::Empty);
    last.map_or(0, |last| last + row.cells[last].width.cells().max(1))
}
