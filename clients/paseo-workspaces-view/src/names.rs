//! The names of what is drawn here. They are Paseo's test IDs.

use paseo_client::subagents::SubagentKey;
use paseo_ui::names::Name;
use paseo_workspaces::importing::SessionKey;
use paseo_workspaces::worktree_setup::Number;
use paseo_workspaces::{
    ExplorerView, GroupId, GroupKey, HostId, LabelColor, LabelName, Launch, PaneId, ProjectKey,
    State, Subject, WorkspaceKey,
};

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
/// In place of the picture of a project that is being removed.
pub const REMOVING: Name = Name::new("project-status-indicator-archiving");
/// Not in Paseo, where it has none.
pub const REMOVING_SPINNER: Name = Name::new("project-removing-spinner");
pub const ARCHIVING: Name = Name::new("workspace-archive-pending-indicator");
pub const ARCHIVING_SPINNER: Name = Name::new("workspace-archive-pending-spinner");
/// Not in Paseo, where it has only a label.
pub const CHANGE_REQUEST: Name = Name::new("sidebar-workspace-change-request");
pub const SERVICE: Name = Name::new("workspace-service");
pub const UNHEALTHY_SERVICE: Name = Name::new("workspace-service-unhealthy");

pub const HEADER_TITLE: Name = Name::new("workspace-header-title");
pub const HEADER_PROJECT: Name = Name::new("workspace-header-subtitle");
pub const HEADER_REFUSAL: Name = Name::new("workspace-refusal-header-button");
pub const HEADER_MENU_BUTTON: Name = Name::new("workspace-header-menu-trigger");
pub const HEADER_MENU: Name = Name::new("workspace-header-menu");
pub const COPY_FOLDER: Name = Name::new("workspace-header-copy-path");
pub const HEADER_IMPORT: Name = Name::new("workspace-header-import-agent");
/// Those of the header's menu in a narrow window.
pub const HEADER_EXIT_FOCUS: Name = Name::new("workspace-header-exit-focus-mode");
pub const HEADER_SPLIT_RIGHT: Name = Name::new("workspace-header-split-right");
pub const HEADER_SPLIT_DOWN: Name = Name::new("workspace-header-split-down");
pub const HEADER_MAXIMIZE: Name = Name::new("workspace-header-maximize");
pub const HEADER_SCRIPTS: Name = Name::new("workspace-header-scripts");
pub const HEADER_REOPEN: Name = Name::new("workspace-header-reopen-closed-tab");
pub const HEADER_ARCHIVE: Name = Name::new("workspace-header-archive-workspace");
pub const HEADER_EDIT_PROFILES: Name = Name::new("workspace-header-edit-terminal-profiles");
/// A service is not well.
pub const HEADER_ATTENTION: Name = Name::new("workspace-header-menu-attention");

pub fn header_profile(id: &str) -> Name {
    Name::of("workspace-header-terminal-profile", id)
}

pub fn script_row(name: &str) -> Name {
    Name::of("workspace-scripts-row", name)
}

/// On the page of a script.
pub fn script_action(script: &str, action: &str) -> Name {
    Name::of("workspace-script", format_args!("{script}-{action}"))
}

pub const SHOW_SETUP: Name = Name::new("workspace-header-show-setup");
pub const COPY_BRANCH: Name = Name::new("workspace-header-copy-branch-name");
/// In the menu of the header.
pub const ARCHIVED_AGENTS: Name = Name::new("workspace-header-archived-agents");
pub const ALL_ARCHIVED: Name = Name::new("archived-agents-menu-show-all");

pub fn archived_agent(id: &str) -> Name {
    Name::of("archived-agents-menu-agent", id)
}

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
pub const SWITCHER: Name = Name::new("workspace-tab-switcher");
pub const SWITCHER_BUTTON: Name = Name::new("workspace-tab-switcher-trigger");
/// At its end.
pub const SWITCHER_NEW_AGENT: Name = Name::new("workspace-tab-switcher-new-agent");
pub const SWITCHER_NEW_TERMINAL: Name = Name::new("workspace-tab-switcher-new-terminal");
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
/// How many lines changed in the workspace. It leads to the changes.
pub const CHANGED_LINES: Name = Name::new("composer-diff-stat-pill");
/// In place of the message box, below what a subagent of a provider said.
pub const PARENT: Name = Name::new("parent-agent-callout");
pub const OPEN_PARENT: Name = Name::new("parent-agent-callout-open");
pub const PANE_SUBTITLE: Name = Name::new("provider-subagent-pane-subtitle");
pub const AGENT_SUBTITLE: Name = Name::new("agent-pane-subtitle");
pub const PLACE: Name = Name::new("sidebar-workspace-project");
pub const LINES: Name = Name::new("workspace-meta-diff");

pub fn subagents_part(at: usize) -> Name {
    Name::of("subagents-track-header-segment", at)
}

/// Not in Paseo, where they have the names of those of the other rows.
pub const EXPLORER_TABS: Name = Name::new("explorer-tabs-row");
pub const EXPLORER_TABS_SCROLL: Name = Name::new("explorer-tabs-scroll");
pub const EXPLORER_NEW_TAB: Name = Name::new("explorer-new-tab-button");

pub fn explorer_tab(view: ExplorerView) -> Name {
    Name::of("workspace-tab", view.kind())
}

pub fn tab(subject: &Subject) -> Name {
    match subject {
        Subject::Agent(id) => Name::of("workspace-tab", format_args!("agent_{id}")),
        Subject::Terminal(id) => Name::of("workspace-tab", format_args!("terminal_{id}")),
        Subject::Subagent(key) => Name::of("workspace-tab", of_subagent(key)),
        Subject::Draft(id) => Name::of("workspace-tab", id),
        Subject::File(path) => Name::of("workspace-tab", format_args!("file_{path}")),
        Subject::Changes(own) => Name::of("workspace-tab", own.name()),
        Subject::Setup(id) => Name::of("workspace-tab", format_args!("setup_{id}")),
        Subject::Commit(sha) => Name::of("workspace-tab", format_args!("commit_diff_{sha}")),
        Subject::Browser(id) => Name::of("workspace-tab", format_args!("browser_{id}")),
        Subject::View(view) => explorer_tab(*view),
        Subject::New(number) => Name::of("workspace-tab", format_args!("tab_{number}")),
    }
}

/// With their lengths, no two of them can read the same.
fn of_subagent(SubagentKey { agent, id }: &SubagentKey) -> String {
    let (long, longer) = (agent.encode_utf16().count(), id.encode_utf16().count());
    format!("provider_subagent_{long}_{agent}_{longer}_{id}")
}

pub const EXIT_FOCUS_MODE: Name = Name::new("workspace-exit-focus-mode");
pub const NEW_TAB: Name = Name::new("workspace-new-tab-button");
pub const NEW_TAB_MENU: Name = Name::new("workspace-new-tab-menu");
pub const NEW_AGENT: Name = Name::new("workspace-new-tab-menu-agent");
pub const NEW_TERMINAL: Name = Name::new("workspace-new-tab-menu-terminal");
pub const NEW_BROWSER: Name = Name::new("workspace-new-tab-menu-browser");
pub const NEW_DIFF: Name = Name::new("workspace-new-tab-menu-diff");
pub const EDIT_PROFILES: Name = Name::new("workspace-new-tab-menu-edit-terminal-profiles");
pub const REOPEN_CLOSED: Name = Name::new("workspace-new-tab-menu-reopen-closed");

/// In the menu for new tabs.
pub fn new_tab(launch: Launch) -> Name {
    match launch {
        Launch::Agent => NEW_AGENT,
        Launch::Terminal => NEW_TERMINAL,
        Launch::Changes => Name::new("workspace-new-tab-menu-changes"),
        Launch::Diff => NEW_DIFF,
        Launch::Files => Name::new("workspace-new-tab-menu-files"),
        Launch::Browser => Name::new("workspace-new-tab-menu-browser"),
        Launch::PullRequest => Name::new("workspace-new-tab-menu-pull-request"),
    }
}

pub fn terminal_profile(id: &str) -> Name {
    Name::of("workspace-new-tab-menu-terminal-profile", id)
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
/// The same between two tabs. It has no name in Paseo.
pub const DROP_MARK: Name = Name::new("workspace-tab-drop-indicator");
/// What the user drags around in place of the tab.
pub const DRAGGED_TAB: Name = Name::new("workspace-tab-drag-ghost");

/// Hides the other panes.
pub const MAXIMIZE_PANE: Name = Name::new("workspace-maximize-pane");
/// Brings them back.
pub const RESTORE_PANE: Name = Name::new("workspace-restore-pane");
pub const SPLIT_MENU_BUTTON: Name = Name::new("workspace-split-pane-menu");
pub const SPLIT_MENU: Name = Name::new("workspace-split-pane-menu-content");
pub const SPLIT_RIGHT: Name = Name::new("workspace-split-pane-right");
pub const SPLIT_DOWN: Name = Name::new("workspace-split-pane-down");

/// The cross on a tab.
pub fn close_tab(subject: &Subject) -> Name {
    match subject {
        Subject::Agent(id) => Name::of("workspace-agent-close", id),
        Subject::Terminal(id) => Name::of("workspace-terminal-close", id),
        Subject::Subagent(key) => Name::of("workspace-provider-subagent-close", &key.id),
        Subject::Draft(id) => Name::of("workspace-draft-close", id),
        // Paseo writes what follows in Base64.
        Subject::File(path) => Name::of("workspace-file-close", path),
        Subject::Changes(own) => Name::of("workspace-working-diff-close", own.name()),
        // Paseo writes what follows in Base64 here too.
        Subject::Setup(id) => Name::of("workspace-setup-close", id),
        Subject::Commit(sha) => Name::of("workspace-commit-diff-close", sha),
        Subject::Browser(id) => Name::of("workspace-browser-close", id),
        Subject::View(ExplorerView::Changes) => {
            Name::of("workspace-working-diff-close", ExplorerView::Changes.kind())
        }
        Subject::View(view) => Name::of("workspace", format_args!("{}-close", view.kind())),
        Subject::New(number) => Name::of("workspace-new-tab-close", format_args!("tab_{number}")),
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
        Subject::File(path) => Name::of("workspace-tab-context", format_args!("file_{path}")),
        Subject::Changes(own) => Name::of("workspace-tab-context", own.name()),
        Subject::Setup(id) => Name::of("workspace-tab-context", format_args!("setup_{id}")),
        Subject::Commit(sha) => {
            Name::of("workspace-tab-context", format_args!("commit_diff_{sha}"))
        }
        Subject::Browser(id) => Name::of("workspace-tab-context", format_args!("browser_{id}")),
        Subject::View(view) => Name::of("workspace-tab-context", view.kind()),
        Subject::New(number) => Name::of("workspace-tab-context", format_args!("tab_{number}")),
    }
}

/// One of the items of [`tab_menu`], such as `close-left`.
pub fn tab_menu_item(subject: &Subject, item: &str) -> Name {
    Name::of(tab_menu(subject).as_str(), item)
}

/// The menu of a tab in the list of a phone.
pub fn listed_tab_menu(subject: &Subject) -> Name {
    let own = tab_menu(subject);
    let own = own.as_str().trim_start_matches("workspace-tab-context-");
    Name::of("workspace-tab-menu", own)
}

/// What opens it.
pub fn listed_tab_menu_button(subject: &Subject) -> Name {
    Name::of(listed_tab_menu(subject).as_str(), "trigger")
}

pub fn row(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-row", key)
}

/// What opens the menu of a row.
pub fn kebab(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-kebab", key)
}

/// After a right click on the header of a project.
pub fn project_menu(project: &ProjectKey) -> Name {
    Name::of("sidebar-project-context-menu", project)
}

pub fn open_project_settings(project: &ProjectKey) -> Name {
    Name::of("sidebar-project-menu-open-settings", project)
}

pub fn open_project_window(project: &ProjectKey) -> Name {
    Name::of("sidebar-project-menu-open-new-window", project)
}

pub fn open_project_folder(project: &ProjectKey) -> Name {
    Name::of("sidebar-project-menu-open-folder", project)
}

pub fn remove_project(project: &ProjectKey) -> Name {
    Name::of("sidebar-project-menu-remove", project)
}

/// Beside a row under the mouse, with more about the workspace.
pub const CARD: Name = Name::new("workspace-hover-card");
pub const CARD_NAME: Name = Name::new("hover-card-workspace-name");
pub const CARD_HOST: Name = Name::new("hover-card-workspace-host");
pub const CARD_BRANCH: Name = Name::new("hover-card-workspace-branch");
pub const CARD_FOLDER: Name = Name::new("hover-card-workspace-cwd");
/// Not in Paseo, where they have none.
pub const CARD_CHANGE: Name = Name::new("hover-card-workspace-change");
pub const CARD_CHECKS: Name = Name::new("hover-card-workspace-checks");

/// Archives with one press.
pub fn archive_button(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-archive-button", key)
}

/// `what` is one of the things to do, as Paseo calls it.
pub fn menu_item(what: &str, key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-menu", format_args!("{what}-{key}"))
}

pub fn label_chip(name: &LabelName) -> Name {
    Name::of("workspace-label-chip", name.as_str())
}

/// In the menu that chooses the labels of a workspace.
pub fn label_choice(name: &LabelName) -> Name {
    Name::of("workspace-label-picker-row", name.as_str())
}

/// Opens the menu that makes a label.
pub const CREATE_LABEL: Name = Name::new("workspace-label-picker-create");
/// Why the last change to the labels did not work.
pub const LABEL_PROBLEM: Name = Name::new("workspace-label-picker-error");
pub const NEW_LABEL: Name = Name::new("workspace-label-picker-create-name");
pub const NEW_LABEL_COLORS: Name = Name::new("workspace-label-picker-create-colors");
pub const SUBMIT_LABEL: Name = Name::new("workspace-label-picker-create-submit");

pub fn label_swatch(color: LabelColor) -> Name {
    Name::of("workspace-label-swatch", color.label().to_lowercase())
}

/// Not in Paseo, where the menu behind the three dots has no name.
pub const ACTIONS: Name = Name::new("sidebar-workspace-actions");

/// The menu after a right click.
pub fn context_menu(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-context-menu", key)
}

pub const SCRIM: Name = Name::new("sidebar-workspace-trailing-scrim");

/// In place of the title, while the user writes another one.
pub fn rename_field(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-rename-input", key)
}

/// Not in Paseo, where it has no name.
pub const TITLE_PLACE: Name = Name::new("sidebar-workspace-rename-place");

pub fn rename_sheet(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-rename-modal", key)
}

pub fn title(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-title", key)
}

/// The number of the row, for the keys that go to it.
pub fn number(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-number", key)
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

pub const SETUP: Name = Name::new("workspace-setup-panel");
/// Nobody sees it. A screen reader says how the setup is.
pub const SETUP_STATUS: Name = Name::new("workspace-setup-status");
pub const SETUP_BLOCKED: Name = Name::new("workspace-setup-blocked");
/// Not in Paseo, where the next ones have none.
pub const SETUP_RUN: Name = Name::new("workspace-setup-run");
pub const SETUP_NOT_STARTED: Name = Name::new("workspace-setup-run-error");
pub const SETUP_UNKNOWN: Name = Name::new("workspace-setup-alert");
pub const SETUP_WAITS: Name = Name::new("workspace-setup-spinner");
pub const SETUP_NOTHING: Name = Name::new("workspace-setup-empty");
pub const SETUP_PROBLEM: Name = Name::new("workspace-setup-error");

pub fn setup_command(number: Number) -> Name {
    Name::of("workspace-setup-command", number.0)
}

/// Paseo calls all of them `workspace-setup-log`.
pub fn setup_log(number: Number) -> Name {
    Name::of("workspace-setup-log", number.0)
}

pub fn setup_problem(number: Number) -> Name {
    Name::of(SETUP_PROBLEM.as_str(), number.0)
}

pub const RECENT: Name = Name::new("workspace-switcher-hud");
pub const RECENT_BACKDROP: Name = Name::new("workspace-switcher-backdrop");
pub const RECENT_LIST: Name = Name::new("workspace-switcher-list");
pub const RECENT_FOOTER: Name = Name::new("workspace-switcher-footer");
pub const RECENT_NO_PROJECT: Name = Name::new("workspace-switcher-no-project-icon");

pub fn recent_row(key: &WorkspaceKey) -> Name {
    Name::of("workspace-switcher-row", key)
}

/// `number` is the key that opens the workspace.
pub fn recent_key(number: usize) -> Name {
    Name::of("workspace-switcher-keycap", number)
}

pub const ADDING: Name = Name::new("add-project-flow");
pub const ADDING_WAYS: Name = Name::new("add-project-flow-tabs");
pub const ADDING_EXISTING: Name = Name::new("add-project-flow-tab-existing");
pub const ADDING_CLONE: Name = Name::new("add-project-flow-tab-clone");
pub const ADDING_NEW_FOLDER: Name = Name::new("add-project-flow-tab-new-folder");
pub const ADDING_FIELD: Name = Name::new("add-project-flow-input");
pub const ADDING_BROWSE: Name = Name::new("add-project-flow-browse");
pub const ADDING_RESULTS: Name = Name::new("add-project-flow-results");
pub const ADDING_NOTICE: Name = Name::new("add-project-flow-results-notice");
/// Not in Paseo, where it has none.
pub const ADDING_SEARCHES: Name = Name::new("add-project-flow-results-spinner");
pub const ADDING_NAME: Name = Name::new("add-project-flow-name-field");
pub const ADDING_LOCATION: Name = Name::new("add-project-flow-location");
/// Not in Paseo, where it has none.
pub const ADDING_LOCATIONS: Name = Name::new("add-project-flow-locations");
pub const ADDING_PROBLEM: Name = Name::new("add-project-flow-error");
pub const ADDING_SUBMIT: Name = Name::new("add-project-flow-submit");
pub const ADDING_ADD_HOST: Name = Name::new("add-project-flow-add-host");
pub const ADDING_HOST: Name = Name::new("add-project-flow-host-trigger");
/// The original has no name for it.
pub const ADDING_HOSTS: Name = Name::new("add-project-flow-hosts");

pub const HOST_PANEL: Name = Name::new("host-chooser");
/// Not in Paseo, where they have none.
pub const HOST_BACKDROP: Name = Name::new("host-chooser-backdrop");
pub const HOST_CHOICES: Name = Name::new("host-chooser-rows");
pub const HOST_SEARCH_FRAME: Name = Name::new("host-chooser-search-frame");
pub const HOST_SEARCH_CLEAR: Name = Name::new("host-chooser-search-clear");
pub const HOST_SEARCH: Name = Name::new("host-chooser-search");

pub fn host_row(host: &str) -> Name {
    Name::of("host-chooser-row", host)
}

pub const IMPORTING: Name = Name::new("import-session-sheet");
pub const IMPORTING_SCOPE: Name = Name::new("import-session-scope");
pub const IMPORTING_SHOW_ALL: Name = Name::new("import-session-show-all");
pub const IMPORTING_SEARCH: Name = Name::new("import-session-search");
pub const IMPORTING_REFRESH: Name = Name::new("import-session-refresh");
pub const IMPORTING_FILTER: Name = Name::new("import-session-filter-trigger");
/// Not in Paseo, where it has none.
pub const IMPORTING_FILTERS: Name = Name::new("import-session-filters");
/// Not in Paseo, where it has none.
pub const IMPORTING_WAITS: Name = Name::new("import-session-spinner");
pub const IMPORTING_PROBLEMS: Name = Name::new("import-session-provider-errors");
pub const IMPORTING_LIST: Name = Name::new("import-session-list");
pub const IMPORTING_MORE: Name = Name::new("import-session-load-more");
pub const IMPORTING_NOTHING: Name = Name::new("import-session-empty-state");

/// While the user picks out several workspaces.
pub fn checkbox(key: &WorkspaceKey) -> Name {
    Name::of("sidebar-workspace-checkbox", key)
}

/// Asks a provider again that did not tell its sessions.
pub fn importing_retry(provider: &str) -> Name {
    Name::of("import-session-retry", provider)
}

pub fn importing_session(key: &SessionKey) -> Name {
    Name::of(
        "import-session-session",
        format_args!("{}-{}", key.provider, key.handle),
    )
}

pub fn importing_folder(key: &SessionKey) -> Name {
    Name::of(
        "import-session-row-folder",
        format_args!("{}-{}", key.provider, key.handle),
    )
}

/// The frame around [`ADDING_FIELD`].
pub fn adding_field_frame() -> Name {
    Name::of(ADDING_FIELD.as_str(), "container")
}

/// A folder that is there.
pub fn adding_folder(path: &str) -> Name {
    Name::of("add-project-flow-folder", encoded(path))
}

pub fn adding_host(id: &str) -> Name {
    Name::of("add-project-flow-host", id)
}

pub fn adding_repository(id: &str) -> Name {
    Name::of("add-project-flow-repository", id)
}

/// As JavaScript writes a part of an address.
fn encoded(text: &str) -> String {
    text.bytes().fold(String::new(), |mut all, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            all.push(char::from(byte));
        } else {
            all.push_str(&format!("%{byte:02X}"));
        }
        all
    })
}

/// The menu for what the list shows, and how.
pub const DISPLAY: Name = Name::new("sidebar-display-preferences-content");
pub const DISPLAY_GROUPING: Name = Name::new("sidebar-display-grouping");
pub const DISPLAY_SORT: Name = Name::new("sidebar-display-sort");
/// In place of the orders that a daemon is too old for.
pub const DISPLAY_OLD_DAEMON: Name = Name::new("sidebar-sort-update-host");
pub const DISPLAY_TITLE: Name = Name::new("sidebar-display-title-source");
pub const DISPLAY_SHOW: Name = Name::new("sidebar-display-show");
pub const DISPLAY_CHECKS: Name = Name::new("sidebar-display-checks");
pub const DISPLAY_HOSTS: Name = Name::new("sidebar-display-host-filter");
pub const ALL_HOSTS: Name = Name::new("sidebar-host-filter-all");
pub const DISPLAY_PROJECTS: Name = Name::new("sidebar-display-project-filter");
pub const ALL_PROJECTS: Name = Name::new("sidebar-project-filter-all");
pub const DISPLAY_LABELS: Name = Name::new("sidebar-display-label-filter");
pub const UNLABELLED: Name = Name::new("sidebar-label-filter-option-unlabelled");
pub const CLEAR_LABELS: Name = Name::new("sidebar-label-filter-clear");
pub const MANAGE_LABELS: Name = Name::new("sidebar-label-manage");
/// The sheet "Manage labels".
pub const MANAGER: Name = Name::new("workspace-label-manager");
pub const MANAGER_SEARCH: Name = Name::new("workspace-label-manager-search");
pub const MANAGER_NAME: Name = Name::new("workspace-label-manager-name");
/// The frame of the field. Not in Paseo.
pub const MANAGER_NAME_FIELD: Name = Name::new("workspace-label-manager-name-field");
pub const MANAGER_COLORS: Name = Name::new("workspace-label-manager-colors");
pub const MANAGER_DELETE: Name = Name::new("workspace-label-manager-delete");
pub const MANAGER_SAVE: Name = Name::new("workspace-label-manager-save");
pub const MANAGER_PROBLEM: Name = Name::new("workspace-label-manager-error");

pub fn managed_label(name: &LabelName) -> Name {
    Name::of("workspace-label-manager-label", name.as_str())
}

pub fn edit_label(name: &LabelName) -> Name {
    Name::of("workspace-label-manager-edit", name.as_str())
}

pub const DISPLAY_BACKGROUND: Name = Name::new("sidebar-display-background");
/// In the row of a workspace.
pub const BRANCH: Name = Name::new("sidebar-workspace-branch");
pub const PROJECT: Name = Name::new("sidebar-workspace-project");
pub const DIFF: Name = Name::new("sidebar-workspace-diff-stat");

pub fn grouping(word: &str) -> Name {
    Name::of("sidebar-grouping", word)
}

pub fn sort(word: &str) -> Name {
    Name::of("sidebar-sort", word)
}

pub fn title_source(word: &str) -> Name {
    Name::of("sidebar-workspace-title-source", word)
}

pub fn row_item(word: &str) -> Name {
    Name::of("sidebar-row-item", word)
}

pub fn checks_display(word: &str) -> Name {
    Name::of("sidebar-checks-display", word)
}

pub fn trailing(word: &str) -> Name {
    Name::of("sidebar-workspace-trailing", word)
}

pub fn host_choice(host: &HostId) -> Name {
    Name::of("sidebar-host-filter", &host.0)
}

/// Tells where something is.
pub fn host_badge(host: &HostId) -> Name {
    Name::of("host-badge", &host.0)
}

pub fn project_choice(key: &ProjectKey) -> Name {
    Name::of("sidebar-project-filter", &key.0)
}

pub fn label_filter(name: &str) -> Name {
    Name::of("sidebar-label-filter-option", name)
}
