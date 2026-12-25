//! The names of what is drawn here. They are Paseo's test IDs.

use paseo_command_center::{Archived, Row, ShowAll, Tab};
use paseo_ui::names::Name;

use crate::Looks;

pub const PANEL: Name = Name::new("command-center-panel");
/// Not in Paseo.
pub const BACKDROP: Name = Name::new("command-center-backdrop");
pub const HEADER: Name = Name::new("command-center-header");
/// On a phone, with the tabs in it.
pub const SCOPE_BAR: Name = Name::new("command-center-scope-bar");
/// On a phone, with the field in it.
pub const BAR: Name = Name::new("command-center-bar");
pub const FIELD: Name = Name::new("command-center-input-container");
/// Not in Paseo.
pub const CLEAR: Name = Name::new("command-center-clear");
pub const CLOSE: Name = Name::new("command-center-close");
pub const INPUT: Name = Name::new("command-center-input");
pub const SEARCHING: Name = Name::new("command-center-file-search-loading");
pub const TABS: Name = Name::new("command-center-tabs");
pub const SUBLIST: Name = Name::new("command-center-sublist-header");
pub const BACK: Name = Name::new("command-center-sublist-back");
pub const RESULTS: Name = Name::new("command-center-results");
pub const EMPTY: Name = Name::new("command-center-empty");
pub const LOADING: Name = Name::new("command-center-archived-skeleton");
pub const FOOTER: Name = Name::new("command-center-searching-footer");
pub const ERROR: Name = Name::new("command-center-search-error");

pub fn tab(tab: Tab) -> Name {
    let tab = match tab {
        Tab::All => "all",
        Tab::Workspaces => "workspaces",
        Tab::Archived => "archived",
        Tab::Actions => "actions",
    };
    Name::of("command-center-tab", tab)
}

pub fn row<T: Looks>(row: &Row<T>) -> Name {
    match row {
        Row::Workspace(hit) | Row::Archived(Archived::Workspace(hit)) => {
            Name::of("command-center-workspace", &hit.workspace.key)
        }
        Row::Archived(Archived::Agent(agent)) => {
            Name::of("command-center-archived-agent", &agent.id)
        }
        Row::File(path) => Name::of("command-center-file-row", path),
        // Paseo has names for a few of them only.
        Row::Entry(entry) => Name::of("command-center-entry", &entry.id),
        Row::ShowAll(ShowAll::Workspaces) => Name::new("command-center-show-all-archived"),
        Row::ShowAll(ShowAll::Agents) => Name::new("command-center-show-all-archived-agents"),
    }
}

/// The button that brings it back.
pub fn unarchive<T: Looks>(archived: &Archived<T>) -> Name {
    match archived {
        Archived::Workspace(hit) => Name::of("command-center-unarchive", &hit.workspace.key),
        Archived::Agent(agent) => Name::of("command-center-unarchive-agent", &agent.id),
    }
}
