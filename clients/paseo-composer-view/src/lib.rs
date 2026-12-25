//! Draws where people write to an agent: the box, the messages that wait, and what went wrong.
//!
//! [`MessageBox`] is all of it. It tells its owner what the user wants, and the owner tells it what
//! came of that. What happens with a message is decided in `paseo-composer`.

mod controls;
mod disc;
mod message_box;
mod meter;
pub mod names;
mod quiet;
mod references;
mod sizes;
mod waiting;

pub use controls::{mode_icon, option_icon};
pub use message_box::{BoxEvent, FOCUS_KEY, Feed, MessageBox};
pub use references::{ReferenceEvent, References, Repository};
