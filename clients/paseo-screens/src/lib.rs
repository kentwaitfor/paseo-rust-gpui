//! Brings the list of workspaces, the open one and its chats together, and shows in them what a
//! daemon tells.
//!
//! What the user wants of the daemon goes to a [`Daemon`]. The app has one with a connection.

mod attention;
mod closing;
mod daemon;
mod files;
mod key_bar;
mod last;
pub mod names;
mod screens;
mod search;
mod terminal;
mod terminals;
mod waiting;

pub use daemon::{Daemon, FromTerminal, Hear, Told};
pub use screens::Screens;
pub use terminals::{CloseTab, NewTerminal, init};
