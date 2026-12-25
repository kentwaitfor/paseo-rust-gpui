//! Draws the command center over the window.
//!
//! `paseo-command-center` decides what is listed and which row Enter takes. This draws it, and says with
//! [`CenterEvent`] what the user wants. It does not know the connection to the daemons.

mod contents;
mod full;
pub mod names;
mod panel;
mod row;
mod shape;
mod view;
mod waiting;

pub use contents::{Contents, Glyph, Looks, Waits};
pub use view::{CenterEvent, CenterView};
