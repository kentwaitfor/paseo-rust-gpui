//! Which lines of a file stand in which row, and the numbers that they have.

use super::document::{Cell, LineId};
use super::{Hunk, Side};
use crate::changes::Kind;

/// What is in a row: one line, or one of each side.
#[derive(Debug, Clone, PartialEq)]
pub enum Cells<T> {
    One(T),
    Two([Option<T>; 2]),
}

impl<T> Cells<T> {
    pub fn count(&self) -> usize {
        match self {
            Self::One(_) => 1,
            Self::Two(_) => 2,
        }
    }

    pub fn get(&self, column: usize) -> Option<&T> {
        match self {
            Self::One(cell) => (column == 0).then_some(cell),
            Self::Two(cells) => cells.get(column)?.as_ref(),
        }
    }

    /// The cells that are there, with their columns.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (usize, &T)> {
        (0..self.count()).filter_map(|column| Some((column, self.get(column)?)))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        let (one, two) = match self {
            Self::One(cell) => (Some(cell), None),
            Self::Two(cells) => (None, Some(cells)),
        };
        one.into_iter().chain(two.into_iter().flatten().flatten())
    }
}

/// All lines, one below the other.
pub fn unified(hunks: &[Hunk]) -> Vec<Cells<Cell>> {
    let hunks = hunks.iter().enumerate();
    let rows = hunks.flat_map(|(at, hunk)| {
        numbered(at, hunk).map(|line| match line {
            Numbered::Header(cell) | Numbered::Removed(cell) | Numbered::Added(cell) => cell,
            Numbered::Context([_, new]) => new,
        })
    });
    rows.map(Cells::One).collect()
}

/// What was removed on the left, next to what was added in its place on the right.
pub fn split(hunks: &[Hunk]) -> Vec<Cells<Cell>> {
    let mut rows = Vec::new();
    for (at, hunk) in hunks.iter().enumerate() {
        let is_header = |line: &super::Line| line.kind == Kind::Header;
        let header = hunk.lines.iter().position(is_header).unwrap_or(0);
        rows.push(Cells::One(Cell::new(
            Kind::Header,
            LineId {
                hunk: at,
                line: header,
                side: Side::New,
            },
            None,
        )));
        let (mut removed, mut added) = (Vec::new(), Vec::new());
        for line in numbered(at, hunk) {
            match line {
                Numbered::Header(_) => {}
                Numbered::Removed(cell) => removed.push(cell),
                Numbered::Added(cell) => added.push(cell),
                Numbered::Context([old, new]) => {
                    pair(&mut rows, &mut removed, &mut added);
                    rows.push(Cells::Two([Some(old), Some(new)]));
                }
            }
        }
        pair(&mut rows, &mut removed, &mut added);
    }
    rows
}

fn pair(rows: &mut Vec<Cells<Cell>>, removed: &mut Vec<Cell>, added: &mut Vec<Cell>) {
    let count = removed.len().max(added.len());
    let (mut removed, mut added) = (removed.drain(..), added.drain(..));
    rows.extend((0..count).map(|_| Cells::Two([removed.next(), added.next()])));
}

enum Numbered {
    Header(Cell),
    Removed(Cell),
    Added(Cell),
    /// As it is on both sides.
    Context([Cell; 2]),
}

fn numbered(at: usize, hunk: &Hunk) -> impl Iterator<Item = Numbered> {
    let lines = hunk.lines.iter().zip(hunk.numbers()).enumerate();
    lines.map(move |(line, (source, [old, new]))| {
        let cell = |side, number| {
            let id = LineId {
                hunk: at,
                line,
                side,
            };
            Cell::new(source.kind, id, number)
        };
        match source.kind {
            Kind::Header => Numbered::Header(cell(Side::New, None)),
            Kind::Removed => Numbered::Removed(cell(Side::Old, old)),
            Kind::Added => Numbered::Added(cell(Side::New, new)),
            Kind::Context => Numbered::Context([cell(Side::Old, old), cell(Side::New, new)]),
        }
    })
}
