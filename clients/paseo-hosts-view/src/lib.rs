//! Draws how a person adds a daemon.
//!
//! `paseo-hosts` decides what the typed texts mean. This draws them, and says with [`Connect`] what
//! the user wants to reach. It does not know how to connect.

mod add_host;
mod fields;
pub mod names;
mod refusal;
mod refused_host;

pub use add_host::{AddHost, Connect};
pub use refused_host::{RefusedHost, Reply};
