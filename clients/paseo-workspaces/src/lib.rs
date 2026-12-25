//! The list of workspaces, as people see it.
//!
//! [`list`] decides what there is to see, without drawing anything: which groups, which rows are in
//! them and in what order, and what waits behind "Show more". [`Arrangement`] is what the user
//! chose for it.

mod activity;
mod arrangement;
mod change;
mod collation;
mod key;
mod list;
mod project;
mod setup_card;
mod state;
mod tabs;
mod workspace;

pub use activity::{Activities, Activity};
pub use arrangement::{Arrangement, Fold, Grouping, Order, Sort};
pub use change::{ChangeRequest, ChangeState, Checks};
pub use key::{HostId, ProjectKey, WorkspaceKey};
pub use list::{Body, Empty, Group, GroupKey, List, More, Pinned, Row, Rows, Section, list};
pub use project::{Host, Told};
pub use setup_card::{ClosedCards, SetupPlace, has_setup};
pub use state::State;
pub use tabs::{Subject, Tab, Tabs, tab_widths};
pub use workspace::{Heading, Kind, Service, Workspace};
