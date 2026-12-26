//! What reads the output of a program and keeps the screen it makes.

use crate::mouse::{Encoding, Tracking};
use crate::screen::{Cursor, Row};
use crate::size::Size;

/// Rows are counted from the oldest one that is still there: first the history, then the screen.
pub trait Engine {
    fn write(&mut self, output: &[u8]);

    fn resize(&mut self, size: Size);

    fn size(&self) -> Size;

    /// How many rows there are above the screen. A full screen program has none.
    fn history(&self) -> usize;

    /// The next row that goes above the screen pushes the first one out.
    fn is_full(&self) -> bool;

    /// How many rows were ever dropped from the top, because the history was full or erased.
    fn forgotten(&self) -> u64;

    /// How often a program reset the terminal. What was there does not count as forgotten.
    fn resets(&self) -> u64;

    fn row(&self, row: usize) -> Option<Row>;

    /// The address that a program gave to a cell. Neighbors with the same one count as one link.
    fn link(&self, row: usize, column: usize) -> Option<String>;

    /// With its row on the screen, also if a program hid it.
    fn cursor(&self) -> Cursor;

    fn modes(&self) -> Modes;
}

/// What programs chose about the screen and about what they want to hear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modes {
    pub application_cursor: bool,
    pub bracketed_paste: bool,
    pub tracking: Tracking,
    pub encoding: Encoding,
    /// Mode 1004.
    pub reports_focus: bool,
    pub hides_cursor: bool,
    /// The program has a screen of its own, without history.
    pub full_screen: bool,
    /// Mode 2026: what is written now is to be shown at once later.
    pub synchronized: bool,
}
