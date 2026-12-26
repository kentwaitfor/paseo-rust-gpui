//! What the hosts put into the command center: their workspaces and agents, their archives, and the
//! files of the open workspace.
//!
//! A [`Finder`] knows what is typed and what the hosts told, and says what to [`Ask`] them. Nothing
//! here sends, waits or draws.

mod archive;
mod files;
mod finder;
mod known;
mod recovery;
mod rows;
mod wire;

pub use files::FilesTicket;
pub use finder::{Answer, Around, Ask, Finder, Look, Wait};
pub use known::{Can, Host, Hosts, Link};
pub use recovery::{found, inspect, look_up, verdict};
pub use rows::Rows;
pub use wire::{latest_agents, latest_workspaces};
