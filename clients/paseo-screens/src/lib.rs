//! Brings the list of workspaces, the open one and its chats together, and shows in them what a
//! daemon tells.
//!
//! What the user wants of the daemon goes to a [`Daemon`]. The app has one with a connection.

mod adding;
mod attention;
mod boxes;
mod center;
mod closing;
mod daemon;
mod files;
mod keys;
mod last;
pub mod names;
mod screens;
mod terminal;
mod terminals;
mod waiting;
mod workspaces;

pub use adding::{Added, AddsProjects, Matches};
pub use center::{LatestAgents, LatestWorkspaces, SearchesArchive};
pub use daemon::{Answer, Daemon, Delivery, FromTerminal, Hear, Switched, Told, Withdrawn};
pub use last::last_host;
pub use paseo_composer::{Available, Setup};
pub use screens::Screens;
pub use terminals::init;
pub use workspaces::ChangesWorkspaces;
