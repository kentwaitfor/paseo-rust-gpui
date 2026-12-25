//! Brings the list of workspaces, the open one and its chats together, and shows in them what a
//! daemon tells.
//!
//! What the user wants of the daemon goes to a [`Daemon`]. The app has one with a connection.

mod attention;
mod boxes;
mod daemon;
mod last;
pub mod names;
mod screens;
mod subagents;
mod terminal;
mod waiting;

pub use daemon::{Answer, Daemon, FromTerminal, Hear, History, Told, Withdrawn};
pub use last::last_host;
pub use screens::Screens;
