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
mod by_host;
mod change;
mod closed;
mod closing;
mod collation;
mod draft_setup;
mod dragging;
mod drops;
mod elsewhere;
mod everywhere;
mod explorer;
mod failed_setups;
mod filter;
pub mod importing;
mod key;
mod labels;
mod launching;
mod layouts;
mod list;
mod managing;
pub mod new_workspace;
mod on_host;
mod paned_tabs;
mod panes;
mod project;
mod reached;
mod recent;
mod removing;
mod renaming;
mod reordering;
mod retry;
mod scripts;
mod selecting;
mod shown;
mod side_pane;
mod state;
pub mod subagents;
pub mod switcher;
mod tab_sheets;
mod tabs;
#[cfg(test)]
mod testing;
mod tree;
mod workspace;
pub mod worktree_setup;

pub use actions::{Abilities, Action};
pub use activity::{Activities, Activity, archives_with_tab, is_started_here};
pub use archiving::{
    ToArchive, deeper_first, describe_loss, question_before_archiving,
    question_before_archiving_some,
};
pub use arrangement::{Arrange, Arrangement, Fold, Grouping, Order, Sort};
pub use by_host::ByHost;
pub use change::{ChangeRequest, ChangeState, CheckKind, Checks};
pub use closed::{ClosedTab, ClosedTabs};
pub use closing::{Closing, Loss, Question};
pub use draft_setup::DraftSetup;
pub use dragging::{Arrow, Scrolled, Spot, Step, TabDrop, TabPlaces, row_speed};
pub use drops::{DropPlace, Insertion};
pub use elsewhere::{Elsewhere, changed_lines};
pub use everywhere::{Everywhere, Found};
pub use explorer::{Explorer, ExplorerView, OpensRequest};
pub use failed_setups::{FailedSetups, can_show_setup};
pub use filter::{Filter, Labelled};
pub use key::{HostId, ProjectHome, ProjectKey, WorkspaceKey};
pub use labels::{
    Access, Assignment, Catalog, Choice, Choosing, Label, LabelColor, LabelKey, LabelName,
    NewLabel, Outcome,
};
pub use launching::{Dock, Launch, Surroundings};
pub use layouts::Layouts;
pub use list::{
    Body, Choices, Empty, Group, GroupKey, List, More, Pinned, Row, Rows, Section, list,
};
pub use managing::{Draft, End, LabelChange, Managing, question_before_deleting};
pub use on_host::{
    AgentId, AgentKey, Folder, FolderKey, OnHost, ParentKey, SubagentOnHost, TabKey, TerminalId,
    TerminalKey,
};
pub use paned_tabs::{Lost, PanedTabs, TabPlace};
pub use panes::{Direction, Group as PaneGroup, GroupId, Node, PaneId, Panes, Part, Side, moved};
pub use project::{Host, Placed, Told, pictured, placed};
pub use recent::{RECENT, Recent};
pub use removing::{
    Impact, REMOVE_TITLE, WorkspaceLoss, active_workspaces, question_before_removing,
};
pub use renaming::{Renaming, Written};
pub use reordering::{Reordered, Sequence};
pub use retry::Retry;
pub use scripts::{Link, Restarts, Script, Stage, Tone};
pub use selecting::Selection;
pub use shown::{ChecksDisplay, Detail, RowItem, RowItems, Show, Shown, TitleSource, Trailing};
pub use side_pane::{OpensIn, Wish};
pub use state::State;
pub use tab_sheets::TabSheet;
pub use tabs::own_title;
pub use tabs::{
    ChangesTab, FileSpot, Lines, Subject, Tab, Tabs, ToldOfTree, WantedFile, row_scrolls,
    tab_widths,
};
pub use workspace::{Heading, Kind, Service, Workspace};
