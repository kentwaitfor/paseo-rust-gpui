//! The workspaces and agents that the hosts have put away, and a search in them.
//!
//! Each host keeps the client up to date about what it archived last, so a search finds that at
//! once. If a host has more, it searches in the rest. What it answers comes below what is already
//! there, because a list must not move under the user.
//!
//! Nothing here sends or waits: a [`Search`] says what it [`Wants`], and gets the answers.

mod agents;
mod gone;
mod history;
mod known;
mod round;
mod search;
mod wants;
mod workspaces;

pub use agents::ArchivedAgent;
pub use gone::{Gone, Help, Page, Question, Restorable, Return, Verdict};
pub use history::PastAgent;
pub use known::{Host, Known, Latest, Lists, Place};
pub use search::{Failure, Found, Key, Pages, Pause, Scope, Search, Source};
pub use wants::{
    AgentPage, AgentQuery, Answer, History, Ticket, Wants, WorkspacePage, WorkspaceQuery,
};
pub use workspaces::{Agent, Before, LatestWorkspace, Preview, Workspace};
