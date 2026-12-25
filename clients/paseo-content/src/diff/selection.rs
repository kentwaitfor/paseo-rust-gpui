//! What the mouse is on, and what is selected with it.

use std::ops::Range;

use super::clusters::word_at;
use super::document::{Arrangement, Cell, Document, HEADER, PADDING};
use super::fragments::Fragment;
use crate::changes::Kind;

/// A place between two letters. They are in the order in which they are copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub section: usize,
    pub row: usize,
    pub column: usize,
    /// Where it is in the line.
    pub at: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// The bar with the name of a file.
    Header(usize),
    Text {
        /// The place between letters that is closest.
        position: Position,
        /// Where the letter starts that the mouse is on.
        letter: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Position,
    pub head: Position,
}

impl Selection {
    fn ordered(&self) -> [Position; 2] {
        [self.anchor.min(self.head), self.anchor.max(self.head)]
    }

    /// From one stretch of letters to another, with both of them.
    pub fn between(anchor: Range<Position>, head: Range<Position>) -> Self {
        let (first, last) = if head.start < anchor.start {
            (head, anchor)
        } else {
            (anchor, head)
        };
        Self {
            anchor: first.start,
            head: last.end,
        }
    }
}

/// A part of the page that is selected, before the lines are scrolled sideways.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub section: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    /// Where its column has text.
    pub room: (f64, f64),
}

struct Chosen<'a> {
    position: Position,
    cell: &'a Cell,
    text: &'a str,
    range: Range<usize>,
}

impl Document {
    /// What is at a place of the page. `scroll` is how far the page is scrolled, and `sideways` how far the lines of
    /// the file there are.
    pub fn hit(&self, x: f64, y: f64, scroll: f64, sideways: f64) -> Option<Hit> {
        // It covers the lines behind it.
        if let Some(pinned) = self.section_at(scroll) {
            let top = self.header_top(pinned, scroll);
            if (top..top + HEADER).contains(&y) {
                return Some(Hit::Header(pinned));
            }
        }
        let at = self.section_at(y)?;
        let section = &self.sections()[at];
        if y < section.body() {
            return Some(Hit::Header(at));
        }
        let y = y - section.body();
        let rows = section.shown_rows();
        let row = rows.partition_point(|row| row.top + row.height <= y);
        let cells = rows.get(row)?.cells()?;
        let width = self.column_width(cells);
        let column = (x / width).floor().clamp(0., cells.count() as f64 - 1.);
        let x = x - column * width - section.gutter - PADDING + sideways;
        let column = column as usize;
        let cell = cells.get(column)?;
        let line = ((y - rows[row].top) / self.setting.line_height).floor() as usize;
        let fragments = cell.fragments();
        let fragment = fragments.get(line).or(fragments.last());
        let (at_letter, letter) = fragment.map_or((0, 0), |fragment| closest(fragment, x.max(0.)));
        Some(Hit::Text {
            position: Position {
                section: at,
                row,
                column,
                at: at_letter,
            },
            letter,
        })
    }

    fn cell(&self, position: Position) -> Option<(&Cell, &str)> {
        let section = self.sections().get(position.section)?;
        let cells = section.shown_rows().get(position.row)?.cells()?;
        let cell = cells.get(position.column)?;
        Some((cell, cell.text(&section.file)))
    }

    /// The word that a letter belongs to.
    pub fn word(&self, position: Position, letter: usize) -> Option<Range<Position>> {
        let (_, text) = self.cell(position)?;
        let word = word_at(text, letter);
        let at = |at| Position { at, ..position };
        Some(at(word.start)..at(word.end))
    }

    pub fn line(&self, position: Position) -> Option<Range<Position>> {
        let (_, text) = self.cell(position)?;
        let at = |at| Position { at, ..position };
        Some(at(0)..at(text.len()))
    }

    /// Everything, or side by side only one of them: the one that `near` is on, or what is new.
    pub fn all(&self, near: Option<Position>) -> Option<Selection> {
        let rows = || {
            let sections = self.sections().iter().enumerate();
            sections.flat_map(|(at, section)| {
                let rows = section.shown_rows().iter().enumerate();
                rows.filter_map(move |(row, content)| Some((at, row, content.cells()?)))
            })
        };
        let column = (self.setting.arrangement == Arrangement::Split).then(|| {
            let near = near.and_then(|near| Some((near.column, self.cell(near)?.0)));
            match near {
                Some((column, cell)) if cell.kind != Kind::Header => column,
                _ => usize::from(rows().any(|(_, _, cells)| cells.get(1).is_some())),
            }
        });
        let mut cells = rows().flat_map(|(section, row, cells)| {
            let cells = cells.iter();
            let cells = cells.filter(move |(at, _)| column.is_none_or(|column| column == *at));
            cells.map(move |(column, _)| Position {
                section,
                row,
                column,
                at: 0,
            })
        });
        let first = cells.next()?;
        let last = cells.next_back().unwrap_or(first);
        Some(Selection {
            anchor: first,
            head: self.line(last)?.end,
        })
    }

    /// What is selected in each cell. Side by side, a selection that stays on one side has nothing of the other.
    fn chosen(&self, selection: &Selection) -> impl Iterator<Item = Chosen<'_>> {
        let [start, end] = selection.ordered();
        let one_side = self.setting.arrangement == Arrangement::Split && start.column == end.column;
        let sections = self.sections().iter().enumerate();
        let sections = sections
            .skip(start.section)
            .take((end.section + 1).saturating_sub(start.section));
        sections.flat_map(move |(at, section)| {
            let all = section.shown_rows().len();
            let first = if at == start.section { start.row } else { 0 };
            let last = if at == end.section { end.row + 1 } else { all };
            let rows = first.min(all)..last.min(all);
            rows.flat_map(move |row| {
                let cells = section.rows[row].cells();
                let cells = cells.into_iter().flat_map(|cells| cells.iter());
                cells.filter_map(move |(column, cell)| {
                    let is_other = one_side && column != start.column;
                    let place = (at, row, column);
                    let of = |edge: Position| (edge.section, edge.row, edge.column);
                    if is_other || place < of(start) || place > of(end) {
                        return None;
                    }
                    let text = cell.text(&section.file);
                    let from = if place == of(start) { start.at } else { 0 };
                    let to = if place == of(end) { end.at } else { text.len() };
                    let position = Position {
                        section: at,
                        row,
                        column,
                        at: from,
                    };
                    Some(Chosen {
                        position,
                        cell,
                        text,
                        range: from..to,
                    })
                })
            })
        })
    }

    /// The lines of the files, without numbers and signs.
    pub fn copied(&self, selection: &Selection) -> String {
        let texts = self.chosen(selection);
        let texts: Vec<_> = texts
            .map(|chosen| chosen.text.get(chosen.range).unwrap_or(""))
            .collect();
        texts.join("\n")
    }

    /// Where the selection is seen, in the files from `sections`.
    pub fn marks(&self, selection: &Selection) -> impl Iterator<Item = Mark> {
        self.chosen(selection).flat_map(move |chosen| {
            let Position {
                section: at,
                row,
                column,
                ..
            } = chosen.position;
            let section = &self.sections()[at];
            let row = &section.rows[row];
            let width = row.cells().map_or(0., |cells| self.column_width(cells));
            let start = column as f64 * width + section.gutter + PADDING;
            let y = section.body() + row.top;
            let lines = chosen.cell.fragments().iter().enumerate();
            lines.filter_map(move |(line, fragment)| {
                let from = chosen.range.start.max(fragment.range.start);
                let to = chosen.range.end.min(fragment.range.end);
                (from < to).then(|| Mark {
                    section: at,
                    x: start + fragment.width_of(fragment.range.start..from),
                    y: y + line as f64 * self.setting.line_height,
                    width: fragment.width_of(from..to),
                    room: (start, width - section.gutter - PADDING),
                })
            })
        })
    }
}

/// The place between letters that is closest to `x`, and where the letter starts that is there.
fn closest(fragment: &Fragment, x: f64) -> (usize, usize) {
    let mut end = 0.;
    let letters = fragment.letters.iter().map(|letter| {
        end += letter.width;
        (letter, end - letter.width)
    });
    let letters: Vec<_> = letters.collect();
    let closest = letters
        .iter()
        .find(|(letter, start)| x <= start + letter.width / 2.);
    let on = letters
        .iter()
        .find(|(letter, start)| x < start + letter.width)
        .or(letters.last());
    (
        closest.map_or(fragment.range.end, |(letter, _)| letter.start),
        on.map_or(fragment.range.start, |(letter, _)| letter.start),
    )
}
