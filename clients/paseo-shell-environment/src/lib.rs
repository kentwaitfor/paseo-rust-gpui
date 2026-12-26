//! The variables of a desktop app.
//!
//! An app that starts from the Dock or a menu gets few of them, and a short PATH. So it asks the
//! person's shell for the others with [`of_shell`], before it does anything else. All that it starts
//! later gets them too, such as the daemon.
//!
//! [`for_others`] takes out those that are only for the app itself.

mod ask;
#[cfg(unix)]
mod device;
mod others;
mod printed;
mod shell;

use std::collections::BTreeMap;

pub use ask::{Answer, Attempt, End, Failure, Ran, Reason, Runner, Seeker};
#[cfg(unix)]
pub use device::of_shell;
pub use others::for_others;
pub use printed::print_if_asked;
pub use shell::Printer;

pub type Variables = BTreeMap<String, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    MacOs,
    Linux,
}
