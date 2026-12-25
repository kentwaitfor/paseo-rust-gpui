//! The Vim keys of Paseo's editor. They work on anything that is an [`Editor`].
//!
//! They follow the package that Paseo uses, faults included, so that the same keys do the same.

mod actions;
mod dispatch;
mod editor;
mod ex;
mod jumps;
mod keymap;
mod keys;
mod motions;
mod objects;
mod operators;
mod pattern;
mod places;
mod prompt;
mod registers;
mod search;
mod session;
mod state;
mod units;
mod vim;

pub use actions::Pasting;
pub use editor::{
    Caret, Change, Direction, Editor, Indenting, Joins, Page, PlainKey, Selected, Spot, Tags,
    Token, Update,
};
pub use keys::KeyPress;
pub use pattern::Pattern;
pub use prompt::{Asks, Dialog, Notice, Prompt, Reply};
pub use state::{Fault, Mode, Outcome, Shared, Vim};
pub use vim::Press;
