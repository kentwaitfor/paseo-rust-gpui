//! Connects a client to a daemon over real WebSockets, on every target.
//!
//! The rules are those of [`paseo_client::Connection`]. A [`Client`] runs one, and gives the app
//! something to call from any task, whatever executor it runs on.

mod archiving;
mod background_work;
mod changes;
mod checkouts;
mod client;
mod creation;
mod download;
mod files;
mod folders;
mod labels;
mod network;
mod projects;
mod prompts;
mod providers;
mod references;
mod sessions;
mod shelf;
#[cfg(not(target_family = "wasm"))]
mod sqlite;
#[cfg(not(target_family = "wasm"))]
mod ssh;
mod subagents;
mod terminals;
mod tunnel;
mod usage;
mod web;
mod website_icon;
mod workspaces;

#[cfg(target_family = "wasm")]
mod browser;
#[cfg(not(target_family = "wasm"))]
mod http;
#[cfg(target_family = "wasm")]
mod indexed;
#[cfg(not(target_family = "wasm"))]
mod native;
#[cfg(target_family = "wasm")]
mod pictures;

pub use archiving::Archiving;
pub use background_work::FollowedBackgroundWork;
pub use changes::{Changes, ChangesWishes};
pub use checkouts::{Checkout, Progresses, Watched};
pub use client::{
    Client, Early, Event, Followed, FollowedChats, FollowedConfig, Intended, News, Reply, Status,
    Subscription, Synced, Viewer,
};
pub use download::{Announced, Download};
pub use files::{FileNews, OpenFile, WritesHeld};
pub use folders::WorkspaceFolders;
pub use labels::{LookAgain, WorkspaceLabels};
#[cfg(target_family = "wasm")]
pub use pictures::Pictures;
pub use prompts::{Delivered, Missed, Queue, Shows, Undelivered};
pub use providers::Providers;
pub use shelf::{Kept, Shelf, StoreError};
pub use subagents::FollowedSubagents;
pub use terminals::{NewTerminal, WorkspaceTerminals};
pub use usage::{UsageNews, tells_of_usage};
pub use web::{LoadError, load};
pub use website_icon::website_icon;
