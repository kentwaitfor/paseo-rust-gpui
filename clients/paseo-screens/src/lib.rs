//! Brings the list of workspaces, the open one and its chats together, and shows in them what a
//! daemon tells.
//!
//! What the user wants of the daemon goes to a [`Daemon`]. The app has one with a connection.

mod attention;
mod closing;
mod daemon;
mod file;
mod last;
pub mod names;
#[expect(
    dead_code,
    reason = "the screens draw one row of tabs until they use this"
)]
mod paned;
mod screens;
mod terminal;
mod terminals;
mod waiting;

pub use daemon::{Daemon, FromTerminal, Hear, OpenFile, Told};
pub use screens::Screens;
pub use terminals::{CloseTab, NewTerminal, init};
