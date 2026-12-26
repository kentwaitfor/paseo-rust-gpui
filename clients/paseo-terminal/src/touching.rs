//! Selecting text with a finger, in Paseo's app for phones. Written after its `terminal-selection`
//! and `terminal-selection-controller`.
//!
//! All places are in points from the top left of the first cell.

use std::cmp::Ordering;
use std::ops::Range;
use std::time::Duration;

use crate::engine::Engine;
use crate::screen::{Cell, Row, Width};

/// How wide and how high the grip of a handle is.
pub const GRIP: f64 = 18.;
/// How far from the middle of a grip a finger still takes it.
const REACH: f64 = 28.;
/// A finger that moves less than this rests.
const SLOP: f64 = 8.;
/// How long the finger is near an edge before each row that is scrolled.
const BETWEEN_ROWS: Duration = Duration::from_millis(100);
const SEPARATORS: &str = " ()[]{}',\"`";

/// A cell, whose row is counted as by the [`Engine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spot {
    pub row: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    First,
    Last,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
}

impl Place {
    fn from(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }

    fn length(self) -> f64 {
        self.x.hypot(self.y)
    }
}

/// The rows in view, and how large a cell is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub first_row: usize,
    pub rows: usize,
    pub columns: usize,
    /// Its width and height.
    pub cell: (f64, f64),
}

impl View {
    fn height(&self) -> f64 {
        self.rows as f64 * self.cell.1
    }

    fn width(&self) -> f64 {
        self.columns as f64 * self.cell.0
    }

    fn spot(&self, at: Place) -> Option<Spot> {
        if at.x < 0. || at.y < 0. || at.x >= self.width() || at.y >= self.height() {
            return None;
        }
        Some(Spot {
            row: self.first_row + (at.y / self.cell.1) as usize,
            column: (at.x / self.cell.0) as usize,
        })
    }

    fn row_near(&self, y: f64) -> usize {
        let last = self.rows.saturating_sub(1) as f64;
        self.first_row + (y / self.cell.1).floor().clamp(0., last) as usize
    }
}

/// What moves an end of the selection: a line as high as its cell, with a grip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Handle {
    pub end: End,
    /// Where the line is, and where it begins.
    pub line: Place,
    /// The middle of the grip.
    pub grip: Place,
    /// The corner of the grip is at its right, and the rest of it at the left of the line.
    pub is_left: bool,
    /// The grip is above the line, because there is no room below.
    pub is_above: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Finger {
    start: Place,
    at: Place,
    /// From the middle of the end that it moves to the finger.
    offset: Place,
    /// The other end, if it holds a handle.
    fixed: Option<Spot>,
    has_moved: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Touching {
    /// The first and the last cell.
    range: Option<(Spot, Spot)>,
    /// The end that stays while the other one moves.
    anchor: Option<Spot>,
    dragged: Option<End>,
    finger: Option<Finger>,
    scrolls_at: Option<Duration>,
}

fn is_separator(cell: Option<&Cell>) -> bool {
    let Some(cell) = cell else { return true };
    let first = cell.text.first().unwrap_or(' ');
    cell.width != Width::Rest && SEPARATORS.contains(first)
}

fn word(row: &Row, column: usize, columns: usize) -> Range<usize> {
    let is_blank = |at: usize| is_separator(row.cells.get(at));
    if is_blank(column) {
        return column..column + 1;
    }
    let mut start = column;
    while start > 0 && !is_blank(start - 1) {
        start -= 1;
    }
    let mut end = column + 1;
    while end < columns && !is_blank(end) {
        end += 1;
    }
    start..end
}

impl Touching {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn range(&self) -> Option<(Spot, Spot)> {
        self.range
    }

    /// The first rows are gone.
    pub fn forget(&mut self, rows: usize) {
        let Some((first, last)) = self.range.filter(|_| rows > 0) else {
            return;
        };
        if first.row < rows {
            return self.clear();
        }
        let earlier = |spot: Spot| Spot {
            row: spot.row - rows,
            ..spot
        };
        self.range = Some((earlier(first), earlier(last)));
        self.anchor = self.anchor.map(earlier);
        if let Some(finger) = &mut self.finger {
            finger.fixed = finger.fixed.map(earlier);
        }
    }

    /// Those of the ends in view.
    pub fn handles(&self, view: &View) -> Vec<Handle> {
        let Some((first, last)) = self.range else {
            return vec![];
        };
        let in_view = view.first_row..view.first_row + view.rows;
        let ends = [(End::First, first), (End::Last, last)];
        let seen = ends.into_iter().filter(|(_, at)| in_view.contains(&at.row));
        let handle = |(end, at): (End, Spot)| {
            let (width, height) = view.cell;
            let x = (at.column + usize::from(end == End::Last)) as f64 * width;
            let top = (at.row - view.first_row) as f64 * height;
            let is_left = match end {
                End::First => x >= GRIP,
                End::Last => x > view.width() - GRIP,
            };
            let is_above = top + height + GRIP > view.height();
            let grip_top = match is_above {
                true => (top - GRIP).max(0.),
                false => top + height,
            };
            Handle {
                end,
                line: Place { x, y: top },
                grip: Place {
                    x: x + if is_left { -GRIP / 2. } else { GRIP / 2. },
                    y: grip_top + GRIP / 2.,
                },
                is_left,
                is_above,
            }
        };
        seen.map(handle).collect()
    }

    /// A finger came down. Whether it holds a handle now.
    pub fn take(&mut self, at: Place, view: &View) -> bool {
        self.lift();
        let handles = self.handles(view).into_iter();
        let near = handles.map(|handle| (at.from(handle.grip).length(), handle));
        let nearest = near
            .filter(|(away, _)| *away <= REACH)
            .min_by(|(one, _), (other, _)| one.total_cmp(other));
        let Some(((_, handle), (first, last))) = nearest.zip(self.range) else {
            return false;
        };
        let fixed = match handle.end {
            End::First => last,
            End::Last => first,
        };
        let middle = Place {
            y: handle.line.y + view.cell.1 / 2.,
            ..handle.line
        };
        self.anchor = Some(fixed);
        self.dragged = Some(handle.end);
        self.finger = Some(Finger {
            start: at,
            at,
            offset: at.from(middle),
            fixed: Some(fixed),
            has_moved: false,
        });
        true
    }

    /// A finger rests on a word, which is selected from now on.
    pub fn rest(&mut self, engine: &impl Engine, at: Place, view: &View) {
        self.finger = Some(Finger {
            start: at,
            at,
            offset: Place { x: 0., y: 0. },
            fixed: None,
            has_moved: false,
        });
        let Some(spot) = view.spot(at) else {
            return;
        };
        let row = engine.row(spot.row).unwrap_or_default();
        let columns = engine.size().columns() as usize;
        let word = word(&row, spot.column, columns);
        let in_row = |column| Spot { column, ..spot };
        let first = in_row(word.start);
        self.dragged = None;
        self.anchor = Some(first);
        self.range = Some((first, in_row(word.end - 1)));
    }

    /// The finger that holds a handle, or that rested on a word, goes on.
    pub fn go_on(&mut self, at: Place, view: &View, now: Duration) {
        let Some(finger) = &mut self.finger else {
            return;
        };
        finger.at = at;
        finger.has_moved |= at.from(finger.start).length() > SLOP;
        if finger.has_moved || finger.fixed.is_some() {
            self.follow(view);
            self.scrolls_at = Some(now + BETWEEN_ROWS);
        }
    }

    pub fn lift(&mut self) {
        self.finger = None;
        self.scrolls_at = None;
    }

    pub fn wake_at(&self) -> Option<Duration> {
        self.scrolls_at
    }

    /// How many rows to scroll now, because the finger is at the first or the last row.
    /// [`Self::scrolled`] is to follow.
    pub fn scrolls(&mut self, view: &View, now: Duration) -> Option<isize> {
        self.scrolls_at.take_if(|at| *at <= now)?;
        let finger = self.finger?;
        let y = finger.at.from(finger.offset).y;
        if y < view.cell.1 {
            Some(-1)
        } else if y > view.height() - view.cell.1 {
            Some(1)
        } else {
            None
        }
    }

    pub fn scrolled(&mut self, view: &View, now: Duration) {
        self.follow(view);
        self.scrolls_at = Some(now + BETWEEN_ROWS);
    }

    /// The end goes to where the finger is.
    fn follow(&mut self, view: &View) {
        let Some(finger) = self.finger else {
            return;
        };
        let at = finger.at.from(finger.offset);
        let mut row = view.row_near(at.y);
        let last = view.columns as isize - 1;
        let mut column = (at.x / view.cell.0).floor() as isize;
        if let Some(fixed) = finger.fixed {
            // As in JavaScript, a half counts up.
            let boundary = (at.x / view.cell.0 + 0.5).floor() as isize;
            let is_last = match row.cmp(&fixed.row) {
                Ordering::Less => false,
                Ordering::Equal => boundary > fixed.column as isize,
                Ordering::Greater => true,
            };
            column = boundary - isize::from(is_last);
            if column < 0 && is_last {
                row = row.saturating_sub(1);
                column = last;
            } else if column > last && !is_last {
                row += 1;
                column = 0;
            }
        }
        let column = column.clamp(0, last.max(0)) as usize;
        self.move_to(Spot { row, column }, view.columns);
    }

    /// A handle that passes the other one leaves the cell of that one out.
    fn move_to(&mut self, spot: Spot, columns: usize) {
        let fixed = self.anchor.unwrap_or(spot);
        let other = match self.dragged {
            Some(End::First) if spot > fixed => match fixed.column + 1 < columns {
                true => Spot {
                    column: fixed.column + 1,
                    ..fixed
                },
                false => Spot {
                    row: fixed.row + 1,
                    column: 0,
                },
            },
            Some(End::Last) if spot < fixed => match fixed.column.checked_sub(1) {
                Some(column) => Spot { column, ..fixed },
                None => Spot {
                    row: fixed.row.saturating_sub(1),
                    column: columns - 1,
                },
            },
            _ => fixed,
        };
        self.anchor = Some(fixed);
        self.range = Some((other.min(spot), other.max(spot)));
    }

    /// What is selected in each of these rows. Of a wide character it is all or nothing.
    pub fn in_view(&self, engine: &impl Engine, view: Range<usize>) -> Vec<Range<usize>> {
        let Some((first, last)) = self.range else {
            return vec![];
        };
        let columns = engine.size().columns() as usize;
        view.map(|row| {
            if !(first.row..=last.row).contains(&row) {
                return 0..0;
            }
            let start = if row == first.row { first.column } else { 0 };
            let end = match row == last.row {
                true => (last.column + 1).min(columns),
                false => columns,
            };
            if start >= end {
                return 0..0;
            }
            let content = engine.row(row).unwrap_or_default();
            let is_rest = |at: usize| {
                let cell = content.cells.get(at);
                cell.is_some_and(|cell| cell.width == Width::Rest)
            };
            let start = start - usize::from(start > 0 && is_rest(start));
            start..end + usize::from(is_rest(end))
        })
        .collect()
    }

    /// No row has spaces at its end, also where a line goes on in the next one.
    pub fn text(&self, engine: &impl Engine) -> String {
        let Some((first, last)) = self.range else {
            return String::new();
        };
        let rows = first.row..last.row + 1;
        let mut text = String::new();
        for (row, columns) in rows.clone().zip(self.in_view(engine, rows)) {
            let Some(content) = engine.row(row) else {
                break;
            };
            if row > first.row && !content.continues {
                text.push('\n');
            }
            let end = columns.end.min(content.cells.len());
            text.push_str(content.text(columns.start.min(end)..end).trim_end());
        }
        text
    }
}
