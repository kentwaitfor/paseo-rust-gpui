//! What happens with what people write to an agent, without drawing anything.
//!
//! [`Situation`] decides whether a message goes now or waits, and which button there is.
//! [`present`] says what to show of the messages that wait. [`Recall`] brings back what was sent,
//! and [`Drafts`] keeps what was not. [`controls`] is about what the user can choose for the agent,
//! and [`models`] is the list of all its models.

mod context;
pub mod controls;
mod drafts;
mod failure;
pub mod models;
mod queue;
mod recall;
mod sending;

pub use context::Context;
pub use drafts::Drafts;
pub use failure::describe;
pub use queue::{Cause, Names, Queue, Waiting, in_chat, present};
pub use recall::{Arrow, Recall, sent};
pub use sending::{Button, SendBehavior, Situation};
