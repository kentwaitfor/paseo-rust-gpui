//! What there is to see of the pull request of a workspace: its state, its checks and what people
//! wrote about it, and what of this an agent can be given.
//!
//! [`PullRequest::read`] makes it from the answers of the daemon. Nothing here asks for anything.

mod check;
mod entry;
mod folds;
mod for_chat;
mod gitlab;
mod message;
mod request;
mod text;

pub use check::{Check, CheckKey, CheckStatus, Group, Kind, Outcome, Runs, Summary, count};
pub use entry::{Entry, Thread, entries};
pub use folds::Folds;
pub use for_chat::{ForChat, ForChatKind};
pub use gitlab::{Approvals, Pipeline, duration, job, stage};
pub use message::{Comment, Message, MessageKind, Place, Verdict};
pub use request::{Number, PullRequest, RequestState};
