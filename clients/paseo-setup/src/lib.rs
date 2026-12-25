//! The setup that a new user goes through once: when it opens, and where the user is in it.
//!
//! [`Setup`] decides once for each start of the app. It opens if nobody finished it on this device
//! and the daemon has no projects yet. [`Record`] is what is kept of it.

mod record;
mod setup;

pub use record::{RECORD, Record};
pub use setup::{Host, Open, Setup, State, Step, Visit};
