//! The process that has the programs of all terminals. It outlives the daemon, so terminals go on
//! while the daemon restarts, crashes or is updated.
//!
//! The next daemon finds it by the record that it keeps in the data folder. The records, and what
//! happens to a worker that cannot be used any more, are Paseo's, so that Paseo's own command can
//! end the terminals of this daemon too. Only what goes over the socket is different.

mod frames;
mod launch;
mod link;
mod member;
mod messages;
mod owner;
pub mod processes;
mod reaper;
mod record;
mod runtime;
mod serve;
mod socket;
mod workers;

pub use launch::{LAUNCHER, Launch, launch, run_launcher, run_worker};
pub use member::{Hear, Heard, Member, Unanswered};
pub use messages::{Known, Reply, Request};
pub use reaper::{GRACE, NotConfirmed, ReapError, reap, retry, unconfirmed};
pub use record::MARKER;
#[cfg(test)]
pub use serve::tests::launch_inside;
pub use workers::{Newer, NoWorker, Workers};
