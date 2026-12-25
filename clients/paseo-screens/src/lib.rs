//! Brings the list of workspaces, the open one and its chats together, and shows in them what a
//! daemon tells.
//!
//! What the user wants of the daemon goes to a [`Daemon`]. The app has one with a connection.

mod adding;
mod attach;
mod attention;
mod boxes;
mod closing;
mod daemon;
mod files;
mod last;
pub mod names;
mod screens;
#[expect(dead_code, reason = "no tab opens it until tabs can be about a setup")]
mod setups;
mod terminal;
mod terminals;
mod waiting;

pub use adding::{Added, AddsProjects, Matches};
pub use daemon::{Answer, Daemon, Delivery, FromTerminal, Hear, Switched, Told, Waited, Withdrawn};
pub use last::last_host;
pub use paseo_attachments::There;
pub use paseo_composer::{Available, Setup};
pub use screens::Screens;
pub use setups::{FromSetup, PreparesWorktrees, SetupAbilities, Started};
pub use terminals::{CloseTab, NewTerminal, init};
