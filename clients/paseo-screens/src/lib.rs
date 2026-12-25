//! Brings the list of workspaces, the open one and its chats together, and shows in them what a
//! daemon tells.
//!
//! What the user wants of the daemon goes to a [`Daemon`]. The app has one with a connection.

mod adding;
mod archiving;
mod attention;
mod boxes;
mod daemon;
mod importing;
mod labels;
mod last;
mod managing;
pub mod names;
mod near;
mod removing;
mod screens;
mod selecting;
mod sidebar_order;
mod sidebar_view;
mod terminal;
mod waiting;
mod workspaces;

pub use adding::{Added, AddsProjects, Matches};
pub use archiving::ArchivesWorkspaces;
pub use daemon::{Answer, Daemon, FromTerminal, Hear, Told, Withdrawn};
pub use importing::{Imported, ImportsSessions};
pub use labels::LabelsWorkspaces;
pub use last::last_host;
pub use removing::{Removal, RemovesProjects};
pub use screens::Screens;
pub use workspaces::ChangesWorkspaces;
