//! Shows over a narrow window what a wide one shows in tabs beside a chat, such as a file or a
//! subagent.
//!
//! [`TabSheets`] is all of them, one over the other. A [`SheetPane`] is what is in one of them. A
//! list that opens something in its own place shows it as the page of its menu.

pub mod names;
mod pane;
mod stack;

pub use pane::{Mark, PaneEvent, PaneHeader, SheetPane};
pub use stack::{Shown, TabSheets, TabSheetsEvent};
