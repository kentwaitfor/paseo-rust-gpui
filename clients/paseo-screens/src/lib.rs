//! Brings the list of workspaces, the open one and its chats together, and shows in them what a
//! daemon tells.
//!
//! What the user wants of the daemon goes to a [`Daemon`]. The app has one with a connection.

mod adding;
mod answers;
mod archived;
mod archiving;
mod attach;
mod attention;
mod background_work;
mod boxes;
mod closing;
mod create;
mod daemon;
mod files;
mod fork;
mod last;
mod live_choices;
pub mod names;
mod new_agent;
mod new_workspace;
mod notified;
mod offers;
mod profile_sheet;
mod profiles;
mod provider_subagent;
mod reading;
mod references;
mod rewind;
mod screens;
mod sending;
mod subagents;
mod syncing;
mod terminal;
mod terminals;
mod waiting;
mod web;
mod workspaces;

pub use adding::{Added, AddsProjects, Matches};
pub use background_work::BackgroundWork;
pub use daemon::{
    Answer, Daemon, Delivery, FromTerminal, Hear, History, Switched, Told, Waited, Withdrawn,
};
pub use last::last_host;
pub use paseo_attachments::There;
pub use paseo_attachments_view::Fetched;
pub use paseo_chat::Display;
pub use paseo_chat::find::Page;
pub use paseo_chat::outline::Prompts;
pub use paseo_chat_view::Shows;
pub use paseo_composer::{Available, SendBehavior, SendKey, Setup};
pub use reading::Reading;
pub use screens::Screens;
pub use sending::Sending;
pub use terminals::{CloseTab, Find, NewAgent, NewTerminal, NewWorkspace, ReopenTab, init};
pub use web::Web;
pub use workspaces::{Machine, Workspaces};
