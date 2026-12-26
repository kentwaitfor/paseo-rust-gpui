//! Draws what changed in a workspace.
//!
//! [`Panel`] is given what the daemon tells, and says with a [`PanelEvent`] what somebody wants. It
//! asks for nothing by itself. [`CommitPanel`] does the same for a single commit.

pub mod asking;
mod below;
mod body;
mod branches;
mod comments;
mod commit_list;
mod commit_panel;
mod counts;
mod files;
mod git_button;
mod jump;
pub mod names;
mod panel;
mod reviews;
mod text_menu;
mod toolbar;

pub use branches::BranchEvent;
pub use commit_panel::{CommitPanel, CommitSays, Preferred};
pub use git_button::{GitButton, GitButtonStyle, GitEvent, drawing as git_icon};
pub use panel::{Layout, Panel, PanelEvent, Preferences, Shows, Status, Told};
pub use reviews::{Attached, Feedback, Place, Recipient, Reviews};
