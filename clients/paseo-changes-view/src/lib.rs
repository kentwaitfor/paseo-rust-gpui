//! Draws what changed in a workspace.
//!
//! [`Panel`] is given what the daemon tells, and says with a [`PanelEvent`] what somebody wants. It
//! asks for nothing by itself.

mod ago;
pub mod asking;
mod below;
mod body;
mod branches;
mod comments;
mod commit_list;
mod counts;
mod files;
mod git_button;
mod jump;
pub mod names;
mod panel;
mod reviews;
mod toolbar;

pub use branches::BranchEvent;
pub use git_button::{GitButton, GitButtonStyle, GitEvent};
pub use panel::{Layout, Panel, PanelEvent, Preferences, Shows, Status, Told};
pub use reviews::{Attached, Feedback, Place, Recipient, Reviews};
