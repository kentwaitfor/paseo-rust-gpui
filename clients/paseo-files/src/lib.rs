//! The files of a workspace, as a tree and as a search.
//!
//! [`Tree`] and [`Search`] are told what the daemon answers and what a person does. They do nothing by
//! themselves: what has to happen is in [`Tree::take_wishes`].

mod entry;
mod path;
mod search;
mod tree;
mod walks;

pub use entry::{Entry, Folders, Kind, Listing, Preferences, Sort};
pub use path::{ROOT, is_hidden, is_within, parent};
pub use search::{Found, MOST, Matches, Search};
pub use tree::{Change, Edit, Row, Tree, Wish};
pub use walks::{Answer, Request, Target};

/// The connection to the daemon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Connecting,
    Online,
    Offline,
}

pub const DISCONNECTED: &str = "Host disconnected";
