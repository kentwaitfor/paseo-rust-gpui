//! What every client needs to talk to a daemon, whatever it looks like.
//!
//! Nothing here opens a socket, starts a timer or reads the clock, so it works the same on a
//! desktop, a phone and the web, and tests need no waiting. [`Connection`] is told what happened
//! and when, and says what to do about it.

pub mod address;
pub mod background_work;
pub mod cache;
pub mod chat;
pub mod chats;
pub mod checkouts;
pub mod connection;
pub mod creation;
pub mod daemon_config;
pub mod directory;
pub mod files;
pub mod frames;
pub mod hello;
pub mod labels;
mod liveness;
pub mod presence;
pub mod projects;
pub mod prompts;
pub mod providers;
pub mod questions;
pub mod references;
pub mod resume;
pub mod sessions;
pub mod subagents;
pub mod synced;
pub mod terminals;
pub mod time;
pub mod upload;
pub mod workspaces;

pub use connection::{Connection, Effect, Settings, State};
pub use questions::{Ask, Failure, Question};
