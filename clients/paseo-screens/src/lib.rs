//! Brings the list of workspaces, the open one and its chats together, and shows in them what a
//! daemon tells.
//!
//! What the user wants of the daemon goes to a [`Daemon`]. The app has one with a connection.

mod adding;
mod attach;
mod attention;
mod boxes;
mod changing;
mod closing;
mod daemon;
mod files;
mod importing;
mod labels;
mod last;
mod managing;
pub mod names;
mod near;
mod provider_subagent;
mod removing;
mod screens;
mod selecting;
mod sidebar_view;
mod subagents;
mod terminal;
mod terminals;
mod waiting;
mod workspace_archives;

pub use adding::{Added, AddsProjects, Matches};
pub use changing::ChangesWorkspaces;
pub use daemon::{
    Answer, Daemon, Delivery, FromTerminal, Hear, History, Switched, Told, Waited, Withdrawn,
};
pub use importing::{Imported, ImportsSessions};
pub use labels::LabelsWorkspaces;
pub use last::last_host;
pub use paseo_attachments::There;
pub use paseo_composer::{Available, Setup};
pub use removing::{Removal, RemovesProjects};
pub use screens::Screens;
pub use terminals::{CloseTab, NewTerminal, init};
pub use workspace_archives::ArchivesWorkspaces;
