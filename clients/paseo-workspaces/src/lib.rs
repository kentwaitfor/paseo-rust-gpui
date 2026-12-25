//! The list of workspaces, as people see it.
//!
//! [`list`] decides what there is to see, without drawing anything: which groups, which rows are in
//! them and in what order, and what waits behind "Show more". [`Arrangement`] is what the user
//! chose for it.

mod activity;
pub mod adding;
mod arrangement;
mod change;
mod closed;
mod closing;
mod collation;
mod draft_setup;
mod elsewhere;
mod key;
mod layouts;
mod list;
pub mod new_workspace;
mod on_host;
mod project;
mod retry;
mod state;
pub mod subagents;
mod tabs;
#[cfg(test)]
mod testing;
mod workspace;
pub mod worktree_setup;

pub use activity::{Activities, Activity, archives_with_tab};
pub use arrangement::{Arrangement, Fold, Grouping, Order, Sort};
pub use change::{ChangeRequest, ChangeState, Checks};
pub use closed::{ClosedTab, ClosedTabs};
pub use closing::{Closing, Loss, Question};
pub use draft_setup::DraftSetup;
pub use elsewhere::Elsewhere;
pub use key::{HostId, ProjectKey, WorkspaceKey};
pub use layouts::Layouts;
pub use list::{Body, Empty, Group, GroupKey, List, More, Pinned, Row, Rows, Section, list};
pub use on_host::{
    AgentId, AgentKey, Folder, FolderKey, OnHost, ParentKey, SubagentOnHost, TabKey, TerminalId,
    TerminalKey,
};
pub use project::{Host, Placed, Told, placed};
pub use retry::Retry;
pub use state::State;
pub use tabs::{Subject, Tab, Tabs, row_scrolls, tab_widths};
pub use workspace::{Heading, Kind, Service, Workspace};
