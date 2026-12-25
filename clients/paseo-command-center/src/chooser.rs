use crate::{App, List, Move, Row, RowId};

/// What was typed, which row Enter takes, and how far the list is scrolled.
///
/// The marked row stays while more is found, except for what somebody types or a first load that
/// can still put something above it.
#[derive(Debug, Clone, PartialEq)]
pub struct Chooser<T: App> {
    typed: String,
    list: List<T>,
    expected: Expected,
    marked: Option<RowId<T>>,
    /// Only once the pointer moves. A list that moves under it marks nothing.
    marks_by_pointer: bool,
    /// Marks the first row, whatever it is.
    takes_first: bool,
    /// The marked row still has to come into view.
    reveals: bool,
    /// Enter came before the rows did.
    confirms: bool,
    scrolled: f32,
    height: f32,
}

/// What can still come into the list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Expected {
    #[default]
    Nothing,
    /// Something behind the rows that are there.
    More,
    /// Something in any place, because this is the first load.
    Any,
    /// Another list. This one is still for what was typed before.
    Others,
}

/// What to do after a change.
#[derive(Debug, Clone, PartialEq)]
pub struct Settled<T: App> {
    /// Where the list has to be scrolled to.
    pub scrolls_to: Option<f32>,
    /// Enter was waiting for this row.
    pub takes: Option<Row<T>>,
}

impl<T: App> Default for Chooser<T> {
    fn default() -> Self {
        Self {
            typed: String::new(),
            list: List::default(),
            expected: Expected::Nothing,
            marked: None,
            marks_by_pointer: false,
            takes_first: true,
            reveals: true,
            confirms: false,
            scrolled: 0.,
            height: 0.,
        }
    }
}

impl<T: App> Chooser<T> {
    pub fn typed(&self) -> &str {
        &self.typed
    }

    pub const fn list(&self) -> &List<T> {
        &self.list
    }

    pub const fn marked(&self) -> Option<&RowId<T>> {
        self.marked.as_ref()
    }

    pub const fn marks_by_pointer(&self) -> bool {
        self.marks_by_pointer
    }

    /// Somebody typed. The list for it has to follow at once.
    pub fn type_text(&mut self, typed: impl Into<String>) {
        self.typed = typed.into();
        self.start();
    }

    /// Another tab or list is open now. The list for it has to follow at once.
    pub fn turn(&mut self) -> Option<f32> {
        self.start();
        self.marked = None;
        (std::mem::take(&mut self.scrolled) != 0.).then_some(0.)
    }

    fn start(&mut self) {
        self.reveals = true;
        self.takes_first = true;
        self.confirms = false;
        self.marks_by_pointer = false;
    }

    /// The list for what was typed.
    pub fn show(&mut self, list: List<T>, expected: Expected) -> Settled<T> {
        self.list = list;
        self.expected = expected;
        if expected == Expected::Others {
            if self.takes_first {
                self.marked = None;
            }
            return Settled {
                scrolls_to: None,
                takes: None,
            };
        }
        let kept = self.marked_row().filter(|_| !self.takes_first);
        self.marked = kept.or(self.list.rows().next()).map(Row::id);
        self.takes_first &= match expected {
            Expected::Nothing => false,
            Expected::More => self.marked.is_none(),
            _ => true,
        };
        let takes = std::mem::take(&mut self.confirms)
            .then(|| self.marked_row().cloned())
            .flatten();
        Settled {
            scrolls_to: self.reveal(),
            takes,
        }
    }

    fn marked_row(&self) -> Option<&Row<T>> {
        self.list.rows().find(|row| Some(row.id()) == self.marked)
    }

    /// Whether the key did something.
    pub fn step(&mut self, step: Move) -> (bool, Option<f32>) {
        let stops_waiting = std::mem::take(&mut self.confirms);
        let rows: Vec<_> = self.list.rows().map(Row::id).collect();
        if self.expected == Expected::Others || rows.is_empty() {
            return (stops_waiting, None);
        }
        let current = rows
            .iter()
            .position(|row| Some(row) == self.marked.as_ref());
        let next = match (current, step) {
            (None, Move::Next) => 0,
            (current, _) => step.from(current.unwrap_or(0), rows.len()),
        };
        self.marked = rows.into_iter().nth(next);
        self.takes_first = false;
        self.marks_by_pointer = false;
        self.reveals = true;
        (true, self.reveal())
    }

    /// Enter takes the marked row, now or once it is known.
    pub fn confirm(&mut self) -> Option<Row<T>> {
        if self.expected == Expected::Others {
            self.confirms = true;
            return None;
        }
        self.marked_row().cloned()
    }

    pub const fn move_pointer(&mut self) {
        self.marks_by_pointer = true;
    }

    /// How much of the list one sees. Returns where to scroll to.
    pub fn resize(&mut self, height: f32) -> Option<f32> {
        self.height = height;
        self.reveal()
    }

    pub const fn scroll(&mut self, scrolled: f32) {
        self.scrolled = scrolled;
    }

    /// Somebody scrolls, so the marked row can stay where it is.
    pub const fn scroll_by_hand(&mut self) {
        self.reveals = false;
    }

    fn reveal(&mut self) -> Option<f32> {
        if !self.reveals || self.height <= 0. || self.expected == Expected::Others {
            return None;
        }
        let Some(marked) = &self.marked else {
            self.reveals = self.expected != Expected::Nothing;
            return None;
        };
        let (top, bottom) = self.list.place(marked)?;
        self.reveals = false;
        let mut to = self.scrolled.min(top);
        if bottom > self.scrolled + self.height {
            to = bottom - self.height;
        }
        let to = to.max(0.);
        (to != self.scrolled).then(|| {
            self.scrolled = to;
            to
        })
    }
}
