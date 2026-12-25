//! Brings the list of workspaces, the open one and its chats together, and shows in them what a
//! daemon tells.
//!
//! What the user wants of the daemon goes to a [`Daemon`]. The app has one with a connection.

mod adding;
mod archiving;
mod attach;
mod attention;
mod boxes;
mod closing;
mod daemon;
mod files;
mod last;
pub mod names;
mod provider_subagent;
mod removing;
mod rewind;
mod screens;
mod subagents;
mod terminal;
mod terminals;
mod waiting;
mod web;
mod workspaces;

pub use adding::{Added, AddsProjects, Matches};
pub use archiving::ArchivesWorkspaces;
pub use daemon::{
    Answer, Daemon, Delivery, FromTerminal, Hear, History, Switched, Told, Waited, Withdrawn,
};
pub use last::last_host;
pub use paseo_attachments::There;
pub use paseo_attachments_view::Fetched;
pub use paseo_chat::find::Page;
pub use paseo_chat::outline::Prompts;
pub use paseo_composer::{Available, Setup};
pub use removing::{Removal, RemovesProjects};
pub use screens::Screens;
pub use terminals::{CloseTab, Find, NewTerminal, init};
pub use web::Web;
pub use workspaces::ChangesWorkspaces;
