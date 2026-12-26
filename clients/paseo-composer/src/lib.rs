//! What happens with what people write to an agent, without drawing anything.
//!
//! [`Situation`] decides whether a message goes now or waits, and which button there is.
//! [`present`] says what to show of the messages that wait. [`Recall`] brings back what was sent,
//! and [`Drafts`] keeps what was not. [`controls`] is about what the user can choose for the agent,
//! [`models`] is the list of all its models, [`profiles`] has several choices under one name, and
//! [`Switching`] is about going on with another provider. [`Form`] is about an agent that is not there yet, and [`LastUsed`] keeps
//! what the user chose for it.

mod context;
pub mod controls;
mod drafts;
mod failure;
mod form;
mod last_used;
mod live_choices;
pub mod models;
mod own_options;
pub mod profiles;
mod queue;
mod recall;
mod sending;
mod switching;

pub use context::Context;
pub use drafts::{Drafts, For, new_draft};
pub use failure::describe;
pub use form::{Form, Known, Start};
pub use last_used::{Isolation, LastUsed, LaunchTarget};
pub use own_options::{Available, Setup};
pub use queue::{Cause, Names, Queue, Waiting, in_chat, present};
pub use recall::{Arrow, Recall, sent};
pub use sending::{Button, SendBehavior, SendKey, Situation};
pub use switching::{Sent, Staged, Switching, provider_label};
