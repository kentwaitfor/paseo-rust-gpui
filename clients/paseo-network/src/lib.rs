//! Connects a client to a daemon over real WebSockets, on every target.
//!
//! The rules are those of [`paseo_client::Connection`]. A [`Client`] runs one, and gives the app
//! something to call from any task, whatever executor it runs on.

mod client;
mod network;
mod prompts;
mod providers;
mod shelf;
#[cfg(not(target_family = "wasm"))]
mod sqlite;
mod web;

#[cfg(target_family = "wasm")]
mod browser;
#[cfg(target_family = "wasm")]
mod indexed;
#[cfg(not(target_family = "wasm"))]
mod native;

pub use client::{
    Client, Early, Event, Followed, FollowedChats, Intended, News, Reply, Status, Subscription,
    Synced, Viewer,
};
pub use prompts::{Delivered, Missed, Queue, Shows, Undelivered};
pub use providers::Providers;
pub use shelf::{Kept, Shelf, StoreError};
pub use web::{LoadError, load};
