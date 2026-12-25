//! The names of what is drawn here. They are Paseo's test IDs.

use paseo_client::subagents::SubagentKey;
use paseo_ui::names::Name;
use paseo_workspaces::{GroupKey, ProjectKey, State, Subject, WorkspaceKey};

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
/// Not in Paseo, where it has no name.
pub const HEADER_LOADING: Name = Name::new("workspace-header-skeleton");
pub const TABS: Name = Name::new("workspace-tabs-row");
pub const SWITCHER: Name = Name::new("workspace-tab-switcher");
pub const SWITCHER_BUTTON: Name = Name::new("workspace-tab-switcher-trigger");
pub const TABS_SCROLL: Name = Name::new("workspace-tabs-scroll");
/// How its agent or terminal is. Not in Paseo either.
pub const TAB_BADGE: Name = Name::new("workspace-tab-badge");

/// The buttons that float above the message box.
pub const TRACK: Name = Name::new("composer-track-scroll");
pub const STARTER: Name = Name::new("composer-parent-agent-pill");
/// What the agent runs in the background.
pub const BACKGROUND: Name = Name::new("background-work");
pub const BACKGROUND_PANEL: Name = Name::new("background-work-panel");
pub const BACKGROUND_PART: Name = Name::new("background-work-segment-0");
// The original has no names for what is in that list.
pub const BACKGROUND_NOTE: Name = Name::new("background-work-note");
pub const RETRY_BACKGROUND: Name = Name::new("background-work-retry");
// These go before what the daemon calls something in the background, with `Name::of`.
pub const BACKGROUND_ITEM: &str = "background-work-item";
pub const STOP_BACKGROUND: &str = "background-work-stop";
pub const DISMISS_BACKGROUND: &str = "background-work-dismiss";
/// What the agent has set itself to do.
pub const TASKS: Name = Name::new("agent-task-list-header");
pub const TASKS_PANEL: Name = Name::new("agent-task-list-header-panel");
pub const TASKS_PART: Name = Name::new("agent-task-list-header-segment-0");
/// The original has no name for a line of it. This goes before its place.
pub const TASK: &str = "agent-task";
pub const SUBAGENTS: Name = Name::new("subagents-track-header");
pub const SUBAGENTS_PANEL: Name = Name::new("subagents-track-header-panel");
pub const ARCHIVE_FINISHED: Name = Name::new("subagents-track-archive-finished");
pub const NOT_ARCHIVED: Name = Name::new("subagents-track-archive-failed");
// These go before the ID of a subagent, with `Name::of`.
pub const SUBAGENT: &str = "subagents-track-row";
pub const SUBAGENT_FACTS: &str = "subagents-track-row-facts";
pub const SUBAGENT_PLACE: &str = "subagents-track-row-meta";
pub const DETACH_SUBAGENT: &str = "subagents-track-detach";
pub const ARCHIVE_SUBAGENT: &str = "subagents-track-archive";
/// In place of the message box, below what a subagent of a provider said.
pub const PARENT: Name = Name::new("parent-agent-callout");
pub const OPEN_PARENT: Name = Name::new("parent-agent-callout-open");
pub const PANE_SUBTITLE: Name = Name::new("provider-subagent-pane-subtitle");
pub const PLACE: Name = Name::new("sidebar-workspace-project");
pub const LINES: Name = Name::new("workspace-meta-diff");

pub fn subagents_part(at: usize) -> Name {
    Name::of("subagents-track-header-segment", at)
}

pub fn tab(subject: &Subject) -> Name {
    match subject {
        Subject::Agent(id) => Name::of("workspace-tab", format_args!("agent_{id}")),
        Subject::Terminal(id) => Name::of("workspace-tab", format_args!("terminal_{id}")),
        Subject::Subagent(key) => Name::of("workspace-tab", of_subagent(key)),
        Subject::Draft(id) => Name::of("workspace-tab", id),
    }
}

/// With their lengths, no two of them can read the same.
fn of_subagent(SubagentKey { agent, id }: &SubagentKey) -> String {
    let (long, longer) = (agent.encode_utf16().count(), id.encode_utf16().count());
    format!("provider_subagent_{long}_{agent}_{longer}_{id}")
}

pub const NEW_TAB: Name = Name::new("workspace-new-tab-button");
pub const NEW_TAB_MENU: Name = Name::new("workspace-new-tab-menu");
pub const NEW_AGENT: Name = Name::new("workspace-new-tab-menu-agent");
pub const NEW_TERMINAL: Name = Name::new("workspace-new-tab-menu-terminal");
pub const REOPEN_CLOSED: Name = Name::new("workspace-new-tab-menu-reopen-closed");

/// The cross on it.
pub fn close_tab(subject: &Subject) -> Name {
    match subject {
        Subject::Agent(id) => Name::of("workspace-agent-close", id),
        Subject::Terminal(id) => Name::of("workspace-terminal-close", id),
        Subject::Subagent(key) => Name::of("workspace-provider-subagent-close", &key.id),
        Subject::Draft(id) => Name::of("workspace-draft-close", id),
    }
}

/// The dot of one with something that the user wrote and did not send.
pub fn tab_unsaved(subject: &Subject) -> Name {
    let own = tab(subject);
    let own = own.as_str().trim_start_matches("workspace-tab-");
    Name::of("workspace-tab-modified", own)
}

/// What a right click on it opens.
pub fn tab_menu(subject: &Subject) -> Name {
    match subject {
        Subject::Agent(id) => Name::of("workspace-tab-context", format_args!("agent_{id}")),
        Subject::Terminal(id) => Name::of("workspace-tab-context", format_args!("terminal_{id}")),
        Subject::Subagent(key) => Name::of("workspace-tab-context", of_subagent(key)),
        Subject::Draft(id) => Name::of("workspace-tab-context", id),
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
