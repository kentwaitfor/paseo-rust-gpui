//! Places in lines, and marks that stay where they are while the text changes.

use std::cell::Cell;
use std::rc::Rc;

use crate::editor::Change;

/// A line from zero on, and how many units come before the place in it. It can be beyond the text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: i64,
    pub ch: i64,
}

impl Pos {
    pub const fn new(line: i64, ch: i64) -> Self {
        Self { line, ch }
    }

    #[must_use]
    pub const fn beside(self, ch: i64) -> Self {
        Self::new(self.line, self.ch + ch)
    }
}

/// What is selected, as places.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sel {
    pub anchor: Pos,
    pub head: Pos,
}

impl Sel {
    pub const fn new(anchor: Pos, head: Pos) -> Self {
        Self { anchor, head }
    }

    pub fn start(self) -> Pos {
        self.anchor.min(self.head)
    }

    pub fn end(self) -> Pos {
        self.anchor.max(self.head)
    }

    /// The caret is before where it began.
    pub fn is_backward(self) -> bool {
        self.head < self.anchor
    }
}

#[derive(Debug)]
struct Kept {
    at: Cell<Option<usize>>,
    pos: Cell<Pos>,
    goes_on: bool,
}

/// It is gone once the text around it was deleted.
#[derive(Debug, Clone)]
pub struct Mark(Rc<Kept>);

impl Mark {
    /// If it `goes_on`, it is after what is written there.
    pub fn new(at: usize, pos: Pos, goes_on: bool) -> Self {
        Self(Rc::new(Kept {
            at: Cell::new(Some(at)),
            pos: Cell::new(pos),
            goes_on,
        }))
    }

    pub fn find(&self) -> Option<Pos> {
        self.0.at.get().map(|_| self.0.pos.get())
    }

    /// Whether anybody else has it still.
    pub fn is_kept(&self) -> bool {
        Rc::strong_count(&self.0) > 1
    }

    pub fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    pub fn follow(&self, changes: &[Change], pos_of: impl Fn(usize) -> Pos) {
        let Some(at) = self.0.at.get() else { return };
        let at = moved(at, changes, self.0.goes_on, Lost::Inside);
        self.0.at.set(at);
        if let Some(at) = at {
            self.0.pos.set(pos_of(at));
        }
    }
}

/// When a place does not survive a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// If both sides of it were deleted.
    Inside,
    /// If what comes after it was deleted.
    After,
}

/// Where a place is after the changes.
pub fn moved(place: usize, changes: &[Change], goes_on: bool, lost: Lost) -> Option<usize> {
    let mut to = place;
    for Change { range, added } in changes {
        if place < range.start {
            break;
        }
        let is_lost = match lost {
            Lost::Inside => range.start < place && place < range.end,
            Lost::After => place < range.end,
        };
        if is_lost {
            return None;
        }
        let start = to - (place - range.start);
        if range.end > place || range.end == place && !goes_on && range.is_empty() {
            let stays = place == range.start || !goes_on;
            return Some(if stays { start } else { start + added.len() });
        }
        to = to + added.len() - range.len();
    }
    Some(to)
}
