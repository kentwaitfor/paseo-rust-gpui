//! The names of what is drawn here. They are Paseo's test IDs.

use std::fmt::Display;

use paseo_ui::names::Name;
use paseo_workspaces::{GroupId, GroupKey, PaneId, ProjectKey, State, Subject, WorkspaceKey};

/// Not Paseo's. There, the grouping decides what it is called.
pub const LIST: Name = Name::new("sidebar-workspace-list-scroll");
pub const TOP_SCRIM: Name = Name::new("sidebar-top-scrim");

pub const PINNED: Name = Name::new("sidebar-pinned-section");
pub const PINNED_HEADER: Name = Name::new("sidebar-pinned-section-header");
pub const PINNED_MORE: Name = Name::new("sidebar-pinned-show-more");

pub const NO_PROJECTS: Name = Name::new("sidebar-project-empty-state");
pub const ADD_PROJECT: Name = Name::new("sidebar-empty-add-project");
pub const IMPORT_SESSION: Name = Name::new("sidebar-empty-import-session");
pub const ALL_HIDDEN: Name = Name::new("sidebar-filter-empty-state");
pub const CLEAR_FILTERS: Name = Name::new("sidebar-empty-clear-filters");
pub const LOADING: Name = Name::new("sidebar-agent-list-skeleton");

pub const TIMESTAMP: Name = Name::new("sidebar-workspace-timestamp");
/// At the end of a header. The one beside the name of a project is [`project_chevron`].
pub const GROUP_CHEVRON: Name = Name::new("sidebar-group-chevron");
pub const PROJECT_BADGE: Name = Name::new("project-status-badge");
pub const WAITING_RING: Name = Name::new("status-waiting-ring");
pub const ARCHIVING: Name = Name::new("workspace-archive-pending-indicator");
pub const ARCHIVING_SPINNER: Name = Name::new("workspace-archive-pending-spinner");
/// Not in Paseo, where it has only a label.
pub const CHANGE_REQUEST: Name = Name::new("sidebar-workspace-change-request");
pub const SERVICE: Name = Name::new("workspace-service");
pub const UNHEALTHY_SERVICE: Name = Name::new("workspace-service-unhealthy");

pub const HEADER_TITLE: Name = Name::new("workspace-header-title");
pub const HEADER_PROJECT: Name = Name::new("workspace-header-subtitle");
pub const HEADER_MENU_BUTTON: Name = Name::new("workspace-header-menu-trigger");
pub const HEADER_MENU: Name = Name::new("workspace-header-menu");
pub const COPY_FOLDER: Name = Name::new("workspace-header-copy-path");
pub const COPY_BRANCH: Name = Name::new("workspace-header-copy-branch-name");
/// Not in Paseo, where it has no name.
pub const HEADER_LOADING: Name = Name::new("workspace-header-skeleton");

pub const SCRIPTS_BUTTON: Name = Name::new("workspace-scripts-button");
pub const SCRIPTS_MENU: Name = Name::new("workspace-scripts-menu");

pub fn script(name: &str) -> Name {
    Name::of("workspace-scripts-item", name)
}

/// One of the buttons for a script, such as `start`.
pub fn script_button(button: &str, script: &str) -> Name {
    Name::of("workspace-scripts", format_args!("{button}-{script}"))
}

pub const TABS: Name = Name::new("workspace-tabs-row");
pub const TABS_SCROLL: Name = Name::new("workspace-tabs-scroll");
/// How its agent or terminal is. Not in Paseo either.
pub const TAB_BADGE: Name = Name::new("workspace-tab-badge");

pub fn tab(subject: &Subject) -> Name {
    match subject {
        Subject::Agent(id) => Name::of("workspace-tab", format_args!("agent_{id}")),
        Subject::Terminal(id) => Name::of("workspace-tab", format_args!("terminal_{id}")),
    }
}

pub const NEW_TAB: Name = Name::new("workspace-new-tab-button");
pub const NEW_TAB_MENU: Name = Name::new("workspace-new-tab-menu");
pub const NEW_TERMINAL: Name = Name::new("workspace-new-tab-menu-terminal");

pub fn terminal_profile(id: &str) -> Name {
    Name::of("workspace-new-tab-menu-terminal-profile", id)
}

/// What a new tab shows, and the list in it.
pub const NEW_TAB_PAGE: Name = Name::new("workspace-new-tab-panel");
pub const NEW_TAB_LIST: Name = Name::new("workspace-new-tab-launchers");
/// Not in Paseo, where it has no name.
pub(crate) const NEW_TAB_SCROLL: Name = Name::new("workspace-new-tab-scroll");

/// One of its rows, such as `terminal`.
pub fn new_tab_row(id: impl Display) -> Name {
    Name::of("workspace-new-tab", id)
}

pub fn pane(pane: &PaneId) -> Name {
    Name::of("workspace-pane", &pane.0)
}

/// Moves the line behind a part of a group. In Paseo they all have the same name.
pub fn pane_divider(group: &GroupId, at: usize) -> Name {
    Name::of(
        "workspace-split-resize-handle",
        format_args!("{}-{at}", group.0),
    )
}

/// Shows that the line can be moved.
pub fn pane_divider_highlight(group: &GroupId, at: usize) -> Name {
    Name::of(
        "workspace-split-resize-handle-highlight",
        format_args!("{}-{at}", group.0),
    )
}

/// Where a dragged tab would go if the user let it go now.
pub const DROP_PREVIEW: Name = Name::new("split-drop-preview");

/// The cross on a tab.
pub fn close_tab(subject: &Subject) -> Name {
    match subject {
        Subject::Agent(id) => Name::of("workspace-agent-close", id),
        Subject::Terminal(id) => Name::of("workspace-terminal-close", id),
    }
}

/// What a right click on it opens.
pub fn tab_menu(subject: &Subject) -> Name {
    match subject {
        Subject::Agent(id) => Name::of("workspace-tab-context", format_args!("agent_{id}")),
        Subject::Terminal(id) => Name::of("workspace-tab-context", format_args!("terminal_{id}")),
    }
}

/// One of the items of [`tab_menu`], such as `close-left`.
pub fn tab_menu_item(subject: &Subject, item: &str) -> Name {
    Name::of(tab_menu(subject).as_str(), item)
}

pub fn row(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-row", key)
}

pub fn title(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-title", key)
}

pub fn waiting_count(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-waiting-count", key)
}

pub fn heartbeats(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-heartbeat-count", key)
}

/// The picture of its project, on a row outside its group.
pub fn row_project(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-row-project-icon", key)
}

pub fn status(state: State) -> Name {
    Name::of("workspace-status-indicator", state.word())
}

/// The picture of the project of a group. An open group leaves its state to its rows.
pub fn project_state(state: Option<State>) -> Name {
    match state {
        None | Some(State::Done) => Name::new("project-icon-only"),
        Some(state) => Name::of("project-status-indicator", state.word()),
    }
}

pub fn checks(outcome: &str) -> Name {
    Name::of("sidebar-workspace-checks", outcome)
}

/// Of a header with the title of a section.
pub fn section_title(header: &Name) -> Name {
    Name::of(header.as_str(), "title")
}

pub fn section_chevron(header: &Name) -> Name {
    Name::of(header.as_str(), "chevron")
}

/// Not all Paseo's: it names only the one without a project.
pub fn group(key: &GroupKey) -> Name {
    match key {
        GroupKey::NoProject => Name::new("sidebar-no-project-group"),
        GroupKey::Project(project) => Name::of("sidebar-project-group", project),
        GroupKey::State(state) => Name::of("sidebar-state-group", state.word()),
        GroupKey::All => Name::new("sidebar-state-group-all"),
    }
}

pub fn group_header(key: &GroupKey) -> Name {
    match key {
        GroupKey::NoProject => Name::new("sidebar-no-project-group-header"),
        GroupKey::Project(project) => Name::of("sidebar-project-row", project),
        GroupKey::State(state) => Name::of("sidebar-status-group", state.word()),
        GroupKey::All => Name::new("sidebar-status-group-all"),
    }
}

/// Around the rows of a group and the link below them.
pub fn group_rows(key: &GroupKey) -> Name {
    match key {
        GroupKey::NoProject => Name::new("sidebar-workspace-list-no-project"),
        GroupKey::Project(project) => Name::of("sidebar-workspace-list", project),
        GroupKey::State(state) => Name::of("sidebar-status-group-rows", state.word()),
        GroupKey::All => Name::new("sidebar-status-group-rows-all"),
    }
}

pub fn project_chevron(project: &ProjectKey) -> Name {
    Name::of("sidebar-project-chevron", project)
}

/// Starts a new workspace in the group.
pub fn group_add(key: &GroupKey) -> Name {
    match key {
        GroupKey::Project(project) => Name::of("sidebar-project-new-worktree", project),
        _ => Name::new("sidebar-no-project-new-workspace"),
    }
}

pub fn group_more(key: &GroupKey) -> Name {
    match key {
        GroupKey::NoProject => Name::new("sidebar-no-project-show-more"),
        GroupKey::Project(project) => Name::of("sidebar-project-show-more", project),
        GroupKey::State(state) => Name::of("sidebar-status-group-show-more", state.word()),
        GroupKey::All => Name::new("sidebar-status-group-show-more-all"),
    }
}

/// In an open project that has no workspaces.
pub fn first_workspace(project: &ProjectKey) -> Name {
    Name::of("sidebar-project-new-workspace-row", project)
}
