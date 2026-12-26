//! Draws the attachments of a message, before and after it is sent: chips in one line, or a summary
//! that opens a list where they do not fit.

mod album;
mod chip;
mod large;
mod lead;
mod line;
mod list;
pub mod names;
mod summary;

pub use album::{Album, Answered, Ask, Fetch, Fetched};
pub use large::Large;
pub use line::{Line, LineEvent, Room};
