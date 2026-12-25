//! The issues and pull requests that go with a message: those that the user looks for, and those
//! whose links are in the text.
//!
//! Nothing here asks a daemon or waits. [`Searches`] tells what to ask for and keeps the answers, and
//! [`Follow`] tells which links to look up and what to attach.

mod follow;
mod links;
mod remote;
mod searches;

pub use follow::{Follow, REST, Seen, Step, Timer};
pub use links::references;
pub use searches::{Look, Searches};
