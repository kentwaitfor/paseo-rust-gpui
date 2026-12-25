//! The port to the library that understands the output of programs.

use crate::cell::{Cell, Style};
use crate::size::Size;

/// Keeps the cells of a terminal. It has to do what xterm.js does with Paseo's options, also where
/// that is a mistake: with its add-on for grapheme clusters, without its window options.
pub trait Engine {
    type Lines<'a>: Lines
    where
        Self: 'a;

    /// `history` is the most lines to keep above the screen.
    fn new(size: Size, history: usize) -> Self;

    /// Takes the next part of the output, which can end anywhere, also within a character.
    /// Returns what the terminal has to act on, in order.
    fn write(&mut self, output: &[u8]) -> Vec<Signal>;

    fn resize(&mut self, size: Size);
    fn size(&self) -> Size;
    fn cursor(&self) -> Cursor;
    fn modes(&self) -> Modes;

    /// How many lines were ever lost at the top of the screen that was in use then: because its
    /// history was full or erased, or it got smaller. Whoever remembers a line by its number has to
    /// subtract what was lost since. A reset and a switch to the other screen do not count.
    fn lost_lines(&self) -> u64;

    /// How often a program reset the terminal, which leaves nothing of what was there.
    fn resets(&self) -> u64;

    /// The style of the text that comes next.
    fn pen(&self) -> Style;

    /// Whether a full-screen program uses the alternate screen, which has no history.
    fn is_alternate(&self) -> bool;

    /// The lines of the screen in use.
    fn lines(&self) -> Self::Lines<'_>;

    /// Reads the main screen, also while the alternate one is in use.
    fn read_main<R>(&mut self, read: impl FnOnce(Self::Lines<'_>) -> R) -> R;
}

/// The history and the screen below it. Lines count from 0 for the oldest, so a full history moves
/// all of them down by one for every new line.
pub trait Lines {
    fn columns(&self) -> usize;
    /// How many lines are on the screen.
    fn rows(&self) -> usize;
    /// How many lines are above the screen.
    fn history(&self) -> usize;
    /// The column and the row of the cursor on the screen.
    fn cursor(&self) -> (usize, usize);
    /// Whether the text of the line above ran on into this one.
    fn continues(&self, line: usize) -> bool;
    fn cell(&self, line: usize, column: usize) -> Cell;
    /// Adds the text of a cell with all its marks. Nothing if it is blank or the rest of another.
    fn push_text(&self, line: usize, column: usize, text: &mut String);
    /// The address that the cell links to.
    fn link(&self, line: usize, column: usize) -> Option<&str>;

    /// How many lines there are.
    fn count(&self) -> usize {
        self.history() + self.rows()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// One more than the last column when the row is full and the next text will wrap.
    pub column: usize,
    /// On the screen, from 0.
    pub row: usize,
    pub visible: bool,
    /// `None` if no program chose one, so that each client uses its own.
    pub style: Option<CursorStyle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorStyle {
    pub shape: CursorShape,
    pub blinking: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}

/// What programs switched on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modes {
    pub application_cursor_keys: bool,
    pub application_keypad: bool,
    pub bracketed_paste: bool,
    pub insert: bool,
    pub origin: bool,
    pub reverse_wraparound: bool,
    pub focus_events: bool,
    pub wraparound: bool,
    pub mouse_tracking: Option<MouseTracking>,
    pub mouse_encoding: MouseEncoding,
    /// Mode 2026: a program writes a whole picture, and what is shown changes only at its end.
    pub synchronized: bool,
}

/// Which movements of the mouse a program hears about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseTracking {
    /// Only presses, as in X10.
    Presses,
    Clicks,
    Drags,
    Everything,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEncoding {
    Default,
    Sgr,
    SgrPixels,
}

/// Something in the output that is not for the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    Title(String),
    /// A program asks something and waits for the answer.
    Question(Question),
    /// A program wants to hear when the color scheme changes, or no longer.
    SchemeNews(bool),
    /// What the shell integration says, after `633;`.
    Shell(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    /// What kind of terminal this is.
    Attributes,
    Status,
    /// The row and the column of the cursor when it was asked, from 1. The column can be one past
    /// the last.
    Cursor {
        row: usize,
        column: usize,
        /// It was asked in the private form, and so is the answer.
        private: bool,
    },
    Scheme,
    SchemeNews,
    Foreground,
    Background,
    CursorColor,
}
