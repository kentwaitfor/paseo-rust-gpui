//! The list of workspaces, as people see it.
//!
//! [`list`] decides what there is to see, without drawing anything: which groups, which rows are in
//! them and in what order, and what waits behind "Show more". [`Arrangement`] is what the user
//! chose for it.

mod actions;
mod activity;
pub mod adding;
mod archiving;
mod arrangement;
mod change;
mod collation;
mod filter;
pub mod importing;
mod key;
mod labels;
mod list;
mod managing;
mod project;
mod removing;
mod renaming;
mod reordering;
mod selecting;
mod shown;
mod state;
mod tabs;
mod workspace;

pub use actions::{Abilities, Action};
pub use activity::{Activities, Activity};
pub use archiving::{
    ToArchive, deeper_first, describe_loss, question_before_archiving,
    question_before_archiving_some,
};
pub use arrangement::{Arrange, Arrangement, Fold, Grouping, Order, Sort};
pub use change::{ChangeRequest, ChangeState, CheckKind, Checks};
pub use filter::{Filter, Labelled};
pub use key::{HostId, ProjectHome, ProjectKey, WorkspaceKey};
pub use labels::{
    Access, Assignment, Catalog, Choice, Choosing, Label, LabelColor, LabelKey, LabelName,
    NewLabel, Outcome,
};
pub use list::{
    Body, Choices, Empty, Group, GroupKey, List, More, Pinned, Row, Rows, Section, list,
};
pub use managing::{Draft, End, LabelChange, Managing, question_before_deleting};
pub use project::{Host, Told};
pub use removing::{Impact, Loss, REMOVE_TITLE, active_workspaces, question_before_removing};
pub use renaming::{Renaming, Written};
pub use reordering::{Reordered, Sequence};
pub use selecting::Selection;
pub use shown::{ChecksDisplay, Detail, RowItem, RowItems, Show, Shown, TitleSource, Trailing};
pub use state::State;
pub use tabs::{Subject, Tab, Tabs, tab_widths};
pub use workspace::{Heading, Kind, Service, Workspace};
