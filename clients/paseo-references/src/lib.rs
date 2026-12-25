//! The issues and pull requests that go with a message: those that the user looks for, and those
//! whose links are in the text.
//!
//! Nothing here asks a daemon or waits. [`Searches`] tells what to ask for and keeps the answers, and
//! [`Follow`] tells which links to look up and what to attach.
//!
//! In the other direction, [`page`] is where a branch or a file is on the website of its host.

mod follow;
mod links;
mod pages;
mod paths;
mod remote;
mod searches;

pub use follow::{Follow, REST, Seen, Step, Timer};
pub use links::references;
pub use pages::{Page, Place, page};
pub use searches::{Look, Searches};
