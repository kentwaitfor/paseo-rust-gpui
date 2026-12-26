//! What the keys need from an editor.

use std::ops::Range;
use std::time::Duration;

/// What is selected, from where it began to where the caret is. All places in the text are counted in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Selected {
    pub anchor: usize,
    pub head: usize,
}

impl Selected {
    pub const fn at(place: usize) -> Self {
        Self {
            anchor: place,
            head: place,
        }
    }

    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub const fn is_empty(self) -> bool {
        self.anchor == self.head
    }
}

/// Puts something else in the place of a part of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub added: String,
}

/// What happened to the text at once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    /// In the order of the text. They do not overlap, and count in the text before all of them.
    pub changes: Vec<Change>,
    /// Somebody said what is selected now, even if it was the same before.
    pub selects: bool,
}

/// What is undone together with a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joins {
    /// What was done just before, if it could have been typed in one go.
    AsTyped,
    /// Whatever was done before.
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Back,
    Ahead,
}

impl Direction {
    pub const fn ahead_if(is_ahead: bool) -> Self {
        if is_ahead { Self::Ahead } else { Self::Back }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Indenting {
    More,
    Less,
    /// As the language wants it.
    Anew,
}

/// Keys that do what they do without Vim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlainKey {
    Left,
    Right,
    Up,
    Down,
    Backspace,
    Delete,
}

/// What the language says about a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Comment,
    Text,
    Other,
}

/// An element of a language with tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tags {
    pub open: Range<usize>,
    pub close: Range<usize>,
}

/// Where a caret is that goes up and down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caret {
    pub place: usize,
    /// It is at the end of a row, not at the start of the next one.
    pub ends_row: bool,
    /// How far from the left it wants to be.
    pub wanted: Option<f64>,
}

/// Where a letter is, from the corner of the text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub left: f64,
    pub top: f64,
    pub bottom: f64,
}

/// What is in sight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Page {
    /// How far the text is scrolled.
    pub left: f64,
    pub top: f64,
    pub height: f64,
    /// How high the editor is with everything that belongs to it.
    pub whole_height: f64,
    pub line_height: f64,
    /// Where the corner of the text is in the window.
    pub corner: (f64, f64),
}

/// An editor whose lines end with a line feed. Everything that changes it says what happened.
pub trait Editor {
    fn text(&self) -> &str;
    fn line_count(&self) -> usize;
    /// Which part of the text a line is, without its break. Lines count from zero.
    fn line_range(&self, line: usize) -> Range<usize>;
    fn line_at(&self, place: usize) -> usize;
    fn selected(&self) -> Selected;
    fn can_change(&self) -> bool;

    fn select(&mut self, selected: Selected);
    /// Changes the text. Without `selected`, what is selected goes along with the text around it.
    fn change(&mut self, changes: &[Change], selected: Option<Selected>, joins: Joins);
    fn undo(&mut self) -> Update;
    fn redo(&mut self) -> Update;
    fn indent(&mut self, indenting: Indenting) -> Update;
    /// Breaks the line at the caret, and indents the new one.
    fn break_line(&mut self, joins: Joins) -> Update;
    fn press(&mut self, key: PlainKey) -> Update;
    /// Goes to the start or the end of the row on the screen, as Home and End do.
    fn go_to_row_edge(&mut self, direction: Direction) -> Update;

    fn token(&self, place: usize) -> Token;
    /// The other one of the bracket that is before or after a place.
    fn matching_bracket(&self, place: usize, direction: Direction) -> Option<Range<usize>>;
    fn tags(&self, place: usize) -> Option<Tags>;

    /// `None` if the place is too far from what is in sight.
    fn spot(&self, place: usize) -> Option<Spot>;
    /// `None` if it is not drawn, or in the last line and that one is empty.
    fn place_at(&self, x: f64, y: f64) -> Option<usize>;
    /// Goes to the next row, or so far down or up.
    fn beside(&self, caret: Caret, direction: Direction, distance: Option<f64>) -> Caret;
    fn page(&self) -> Page;
    fn scroll_to(&mut self, left: Option<f64>, top: Option<f64>);
    /// Scrolls until the place, or else the caret, can be seen.
    fn reveal(&mut self, place: Option<usize>);

    fn copy(&mut self, text: &str);
    /// A time that only grows.
    fn now(&self) -> Duration;
}
