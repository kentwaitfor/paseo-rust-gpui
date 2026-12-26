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
mod away;
mod background_work;
mod beside;
mod boxes;
mod center;
mod changes;
mod changing;
mod closing;
mod commit;
mod create;
mod daemon;
mod download;
mod explorer;
mod file;
mod files;
mod finding;
mod fork;
mod importing;
mod kept_tabs;
mod key_bar;
mod keys;
mod labels;
mod last;
mod links;
mod live_choices;
mod managing;
pub mod names;
mod near;
mod new_agent;
mod new_workspace;
mod offers;
mod parts;
mod profile_sheet;
mod profiles;
mod provider_subagent;
mod reading;
mod references;
mod removing;
mod repository;
mod request;
mod rewind;
mod screens;
mod scripts;
mod search;
mod selecting;
mod sending;
mod sidebar_order;
mod sidebar_view;
mod subagents;
mod syncing;
mod terminal;
mod terminals;
mod themes;
mod tree;
mod unsent;
mod waiting;
mod web;
mod workspace_archives;
mod workspaces;

pub use adding::{Added, AddsProjects, Matches};
pub use away::KnowsArchived;
pub use background_work::BackgroundWork;
pub use center::{LatestAgents, LatestWorkspaces, SearchesArchive};
pub use changing::ChangesWorkspaces;
pub use daemon::{
    Answer, Can, Checkout, Daemon, Delivery, FromCheckout, FromTerminal, Hear, History, Look,
    OpenFile, Switched, Told, Tree, Waited, Withdrawn,
};
pub use importing::{Imported, ImportsSessions};
pub use labels::LabelsWorkspaces;
pub use last::last_host;
pub use paseo_attachments::There;
pub use paseo_attachments_view::Fetched;
pub use paseo_chat::Display;
pub use paseo_chat::find::Page;
pub use paseo_chat::outline::Prompts;
pub use paseo_chat_view::Shows;
pub use paseo_composer::{Available, SendBehavior, SendKey, Setup};
pub use reading::Reading;
pub use removing::{Removal, RemovesProjects};
pub use screens::Screens;
pub use sending::Sending;
pub use terminals::init;
pub use themes::Themes;
pub use web::Web;
pub use workspace_archives::ArchivesWorkspaces;
pub use workspaces::{Machine, Workspaces};
