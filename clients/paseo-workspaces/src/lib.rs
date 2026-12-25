//! The list of workspaces, as people see it.
//!
//! [`list`] decides what there is to see, without drawing anything: which groups, which rows are in
//! them and in what order, and what waits behind "Show more". [`Arrangement`] is what the user
//! chose for it.

mod activity;
pub mod adding;
mod arrangement;
mod change;
mod closing;
mod collation;
mod failed_setups;
mod key;
mod layouts;
mod list;
mod project;
mod state;
pub mod subagents;
mod tabs;
#[cfg(test)]
mod testing;
mod workspace;
pub mod worktree_setup;

pub use activity::{Activities, Activity};
pub use arrangement::{Arrangement, Fold, Grouping, Order, Sort};
pub use change::{ChangeRequest, ChangeState, Checks};
pub use closing::{Closing, Loss, Question, can_close};
pub use failed_setups::{FailedSetups, can_show_setup};
pub use key::{HostId, ProjectKey, WorkspaceKey};
pub use layouts::Layouts;
pub use list::{Body, Empty, Group, GroupKey, List, More, Pinned, Row, Rows, Section, list};
pub use project::{Host, Placed, Told, placed};
pub use state::State;
pub use tabs::{Subject, Tab, Tabs, row_scrolls, tab_widths};
pub use workspace::{Heading, Kind, Service, Workspace};
