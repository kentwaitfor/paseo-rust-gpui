//! The changes of whole files in one long page, as Paseo's Git screen shows them: one below the other or side by side,
//! and with long lines wrapped or not.
//!
//! All lengths are in points. A page can be so long that they need the precision of `f64`.

mod anchor;
pub(crate) mod clusters;
mod counts;
pub(crate) mod document;
pub(crate) mod fragments;
mod lines;
mod rooms;
mod selection;
pub(crate) mod shaping;

pub use anchor::{Anchor, Held};
pub use clusters::word_at;
pub use counts::compact;
pub use document::{
    Arrangement, BORDER, Cell, Content, Document, HEADER, LineId, PADDING, Row, Section, Setting,
    Stretch, window_at,
};
pub use fragments::{Fragment, Letter};
pub use lines::Cells;
pub use rooms::Rooms;
pub use selection::{Hit, Mark, Position, Selection};
pub use shaping::Ruler;

use crate::changes::Kind;

/// A file that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: String,
    /// Where it was before, if it was moved.
    pub old_path: Option<String>,
    pub change: Change,
    pub additions: u64,
    pub deletions: u64,
    pub body: Body,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Deleted,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Hunks(Vec<Hunk>),
    Binary,
    TooLarge,
}

/// Changed lines that are close to each other, with some around them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// The numbers of the first line and how many there are, before and after the change.
    pub old: Span,
    pub new: Span,
    pub lines: Vec<Line>,
}

impl Hunk {
    /// The numbers that each line had before and has now. The ones with a header have none.
    pub fn numbers(&self) -> impl Iterator<Item = [Option<u64>; 2]> {
        let mut next = [self.old.start, self.new.start];
        self.lines.iter().map(move |line| {
            let is_there = match line.kind {
                Kind::Header => [false, false],
                Kind::Removed => [true, false],
                Kind::Added => [false, true],
                Kind::Context => [true, true],
            };
            let mut number = |side: usize| {
                is_there[side].then(|| {
                    next[side] += 1;
                    next[side] - 1
                })
            };
            [number(0), number(1)]
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u64,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    /// Without the sign that it has in Git's output.
    pub text: String,
    pub pieces: Vec<Piece>,
}

/// A piece of a line that has one color.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub length: usize,
    /// What it is in its language, as the daemon calls it.
    pub style: Option<String>,
}

/// Before or after the change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Old,
    New,
}

/// A line of a file by its number, as somebody can write about it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Spot {
    pub path: String,
    pub side: Side,
    pub number: u64,
}
