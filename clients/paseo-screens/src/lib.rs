//! Brings the list of workspaces, the open one and its chats together, and shows in them what a
//! daemon tells.
//!
//! What the user wants of the daemon goes to a [`Daemon`]. The app has one with a connection.

mod attention;
mod daemon;
mod last;
pub mod names;
mod screens;
mod terminal;
mod waiting;

pub use daemon::{Daemon, FromTerminal, Hear, Told};
pub use screens::Screens;
