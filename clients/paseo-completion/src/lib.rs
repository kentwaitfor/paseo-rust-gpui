//! What the message box offers while somebody writes: commands after a `/`, and files after an `@`.
//!
//! [`Typed::at`] finds what the caret is in, [`Command::matching`] finds the commands that fit, and
//! a [`Menu`] is what there is to see. Its best entry is the last one, because the list is above the
//! text.

mod commands;
mod menu;
mod order;
mod typed;

pub use commands::{Command, Own, Place, Provided, Source};
pub use menu::{
    Chosen, Commands, Entry, File, Files, Key, Menu, Missing, Pick, REVEAL, SEARCH_DELAY, Sign,
    Status,
};
pub use typed::{Mention, Slash, Typed};
