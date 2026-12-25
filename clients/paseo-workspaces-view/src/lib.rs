//! Draws the list of workspaces in the sidebar.
//!
//! `paseo-workspaces` decides what there is to see. This draws it, and says with a [`ListEvent`]
//! what the user wants. It does not know the connection to the daemons.

mod ago;
mod empty;
mod group;
mod mark;
mod meta;
pub mod names;
mod row;
mod section;
mod sizes;
mod view;

pub use view::{ListEvent, ListView};
