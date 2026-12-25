//! The list of workspaces, as people see it.
//!
//! [`list`] decides what there is to see, without drawing anything: which groups, which rows are in
//! them and in what order, and what waits behind "Show more". [`Arrangement`] is what the user
//! chose for it.

mod activity;
mod arrangement;
mod change;
mod closing;
mod collation;
mod drops;
mod key;
mod layouts;
mod list;
mod paned_tabs;
mod panes;
mod project;
mod state;
mod tabs;
mod tree;
mod workspace;

pub use activity::{Activities, Activity};
pub use arrangement::{Arrangement, Fold, Grouping, Order, Sort};
pub use change::{ChangeRequest, ChangeState, Checks};
pub use closing::{Closing, Loss, Question, can_close};
pub use drops::{DropPlace, Insertion};
pub use key::{HostId, ProjectKey, WorkspaceKey};
pub use layouts::Layouts;
pub use list::{Body, Empty, Group, GroupKey, List, More, Pinned, Row, Rows, Section, list};
pub use paned_tabs::{PanedTabs, TabPlace};
pub use panes::{Direction, Group as PaneGroup, GroupId, Node, PaneId, Panes, Part, Side, moved};
pub use project::{Host, Told};
pub use state::State;
pub use tabs::{FileSpot, Lines, Subject, Tab, Tabs, row_scrolls, tab_widths};
pub use workspace::{Heading, Kind, Service, Workspace};
