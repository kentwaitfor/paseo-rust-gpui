//! The names of what this crate draws. They are Paseo's test IDs, except where it says so.

use paseo_settings::Happening;
use paseo_settings::project::ScriptId;
use paseo_ui::names::Name;

use paseo_settings::host::ToolGroup;

use crate::page::{AppPage, HostPage};

/// Not in Paseo.
pub const SETTINGS: Name = Name::new("settings-screen");
pub const LIST: Name = Name::new("settings-sidebar");
pub const LIST_BODY: Name = Name::new("settings-sidebar-scroll-body");
pub const BACK_TO_WORKSPACE: Name = Name::new("settings-back-to-workspace");
pub const BACK: Name = Name::new("header-back-button");
pub const HOST: Name = Name::new("settings-host-picker");
pub use paseo_ui::host_icon::{HOST_DOT, HOST_ICON};
pub const ENABLE_DAEMON: Name = Name::new("settings-enable-built-in-daemon");
pub const ADD_HOST: Name = Name::new("settings-add-host");

pub const DETAIL: Name = Name::new("settings-detail-pane");
pub const DETAIL_TITLE: Name = Name::new("settings-detail-header-title");
pub const DETAIL_BODY: Name = Name::new("settings-detail-scroll-body");

pub const HOSTS: Name = Name::new("client-hosts-section");
pub const HOSTS_INFO: Name = Name::new("client-hosts-section-info");
pub const HOSTS_CARD: Name = Name::new("client-hosts-card");
pub const HOSTS_ENABLE_DAEMON: Name = Name::new("client-hosts-enable-built-in-daemon");
pub const HOSTS_ADD: Name = Name::new("client-hosts-add-row");
pub const HOST_PAGE: Name = Name::new("client-host-detail-page");
pub const HOST_TITLE: Name = Name::new("client-host-detail-title");
pub const HOST_BACK: Name = Name::new("client-host-detail-back");
pub const HOST_PROBLEM: Name = Name::new("host-connection-error");
pub const HOST_PROBLEM_ACTION: Name = Name::new("host-connection-error-primary-action");
pub const ADD_ROUTE: Name = Name::new("client-host-add-route");
pub const ROUTES: Name = Name::new("host-page-connections-card");
pub const REMOVE_HOST_CARD: Name = Name::new("host-page-remove-host-card");
pub const REMOVE_HOST: Name = Name::new("host-page-remove-host-button");
pub const REMOVE_HOST_SHEET: Name = Name::new("remove-host-confirm-modal");
pub const REMOVE_HOST_CONFIRM: Name = Name::new("remove-host-confirm");
pub const REMOVE_ROUTE_SHEET: Name = Name::new("remove-connection-confirm-modal");
pub const REMOVE_ROUTE_CONFIRM: Name = Name::new("remove-connection-confirm");
/// Not in Paseo.
pub const REMOVE_CANCEL: Name = Name::new("remove-cancel");
pub const RENAME_HOST: Name = Name::new("host-page-label-edit-button");
pub const RENAME_HOST_SHEET: Name = Name::new("host-page-rename-modal");
pub const HOST_LOOK_ICON: Name = Name::new("host-appearance-icon");
/// Not in Paseo.
pub const HOST_LOOK_COLOR: Name = Name::new("host-appearance-color");
pub const HOST_LOOK_BADGE: Name = Name::new("host-appearance-badge-display");
pub const HOST_LOOK_PREVIEW: Name = Name::new("host-appearance-preview");

/// The row of a host in the list of all.
pub fn known_host(server_id: &str) -> Name {
    Name::of("client-host-row", server_id)
}

/// How the sidebar shows a host.
pub fn host_badge(server_id: &str) -> Name {
    Name::of("host-badge", server_id)
}

/// What removes a way to reach a host. Not in Paseo.
pub fn remove_route(at: usize) -> Name {
    Name::of("client-host-remove-route", at)
}

pub const PROJECTS: Name = Name::new("projects-list");
pub const PROJECT_PROBLEM: Name = Name::new("projects-host-errors");
pub const PROJECT_BACK: Name = Name::new("project-settings-back-link");
pub const PROJECT_TITLE: Name = Name::new("page-title");
/// What goes back when there is nothing to change.
pub const PROJECT_LEAVE: Name = Name::new("project-settings-back-button");
pub const EDIT_PROJECT: Name = Name::new("project-edit-button");
pub const PROMPT_ROW: Name = Name::new("host-page-append-system-prompt-card");
pub const EDIT_PROMPT: Name = Name::new("host-page-append-system-prompt-edit");
pub const PROMPT_SHEET: Name = Name::new("host-page-append-system-prompt-sheet");
pub const PROMPT: Name = Name::new("host-page-append-system-prompt-input");
pub const RESET_PROMPT: Name = Name::new("host-page-append-system-prompt-reset");
pub const SAVE_PROMPT: Name = Name::new("host-page-append-system-prompt-save");
pub const TOOLS_CARD: Name = Name::new("host-page-inject-mcp-card");
/// Shows and hides the groups.
pub const TOOLS_ROW: Name = Name::new("host-page-tools-row-toggle");
pub const TOOLS_SWITCH: Name = Name::new("host-page-tools-master-switch");

pub fn tool_group(group: ToolGroup) -> Name {
    match group {
        ToolGroup::Browser => Name::new("host-page-browser-tools-card"),
        group => Name::of("host-page-tool-group", group.id()),
    }
}

pub fn tool_group_switch(group: ToolGroup) -> Name {
    match group {
        ToolGroup::Browser => Name::new("host-page-browser-tools-switch"),
        group => Name::of(tool_group(group).as_str(), "switch"),
    }
}

pub const SKILLS_CARD: Name = Name::new("host-agent-skills-card");
pub const SKILLS_UNAVAILABLE: Name = Name::new("host-agent-skills-unavailable");
// Paseo has no names for these.
pub const SKILLS_PAGE: Name = Name::new("host-agent-skills-docs");
pub const SKILLS_SWITCH: Name = Name::new("host-agent-skills-switch");
pub const UPDATE_SKILLS: Name = Name::new("host-agent-skills-update");
pub const CHOOSE_SKILLS: Name = Name::new("host-agent-skills-choose");
pub const CANCEL_SKILLS: Name = Name::new("skill-selection-cancel");

pub const SKILLS_SHEET: Name = Name::new("skill-selection-sheet");
pub const ALL_SKILLS_CARD: Name = Name::new("skill-selection-all-card");
pub const ALL_SKILLS: Name = Name::new("skill-selection-all");
pub const EACH_SKILL_CARD: Name = Name::new("skill-selection-list-card");
pub const SAVE_SKILLS: Name = Name::new("skill-selection-save");

/// Turns one skill on and off. Not in Paseo.
pub fn skill(name: &str) -> Name {
    Name::of("skill-selection-skill", name)
}

pub const PROVIDERS: Name = Name::new("host-page-providers-card");
pub const PROVIDER_LIST: Name = Name::new("provider-list");
pub const NO_PROVIDERS_YET: Name = Name::new("providers-skeleton");
pub(crate) const NO_PROVIDERS: &str = "Connect to this host to see providers";
pub const PROVIDER_PAGE: Name = Name::new("provider-detail-page");
pub const PROVIDER_BACK: Name = Name::new("provider-detail-back");
pub const PROVIDER_TITLE: Name = Name::new("provider-detail-title");
pub const PROVIDER_DETAIL: Name = Name::new("provider-detail");
pub const PROVIDER_PROBLEM: Name = Name::new("provider-error");
/// Paseo has no name for it.
pub const PROVIDER_ON: Name = Name::new("provider-enabled");
pub const PROVIDER_DOCS: Name = Name::new("provider-docs");
pub const LOOK_AGAIN: Name = Name::new("provider-refresh");
/// Paseo has this name for both lists of models together.
pub const MODELS_SECTION: Name = Name::new("provider-models");
pub const MODELS: Name = Name::new("provider-discovered-models");
pub const MODEL_SEARCH: Name = Name::new("provider-settings-search");
/// Paseo has no name for it.
pub const CLEAR_MODEL_SEARCH: Name = Name::new("provider-settings-search-clear");
pub const SHOWN_BAR: Name = Name::new("provider-shown-models-bar");
pub const RESET_SHOWN: Name = Name::new("provider-shown-models-reset");
pub const RESET_TOAST: Name = Name::new("provider-shown-reset-toast");
pub const UNDO_RESET: Name = Name::new("provider-shown-reset-undo");
pub const ADD_MODEL: Name = Name::new("provider-add-model");
/// The page of a provider over what is open.
pub const PROVIDER_SHEET: Name = Name::new("provider-settings-sheet");
pub const ADD_MODEL_SHEET: Name = Name::new("add-custom-model-sheet");
pub const MODEL_ID: Name = Name::new("add-custom-model-input");
// Paseo has no names for these.
pub const MODEL_PROBLEM: Name = Name::new("add-custom-model-error");
pub const CANCEL_MODEL: Name = Name::new("add-custom-model-cancel");
pub const SAVE_MODEL: Name = Name::new("add-custom-model-save");

pub fn provider(id: &str) -> Name {
    Name::of("provider-row", id)
}

/// Paseo has no name for it.
pub fn provider_switch(id: &str) -> Name {
    Name::of("provider-switch", id)
}

pub fn shown_model(id: &str) -> Name {
    Name::of("provider-shown-model", id)
}

/// Paseo has no name for it.
pub fn remove_model(id: &str) -> Name {
    Name::of("provider-remove-model", id)
}

pub(crate) fn model_label(id: &str) -> Name {
    Name::of("provider-model-label", id)
}

pub(crate) fn model_id(id: &str) -> Name {
    Name::of("provider-model-id", id)
}
pub const ARCHIVE_MERGED_CARD: Name = Name::new("host-page-auto-archive-merged-workspaces-card");
pub const ARCHIVE_MERGED: Name = Name::new("host-page-auto-archive-merged-workspaces-switch");
pub const METADATA: Name = Name::new("metadata-generation-settings");
/// Paseo has no name for it.
pub const METADATA_DOCS: Name = Name::new("metadata-generation-docs");
/// Paseo has no name for it.
pub const METADATA_LOADING: Name = Name::new("metadata-generation-loading");
pub const METADATA_MODE: Name = Name::new("metadata-generation-mode");

/// Paseo has no name for it.
pub fn metadata_mode(mode: &str) -> Name {
    Name::of("metadata-generation-mode", mode)
}

pub const INSTRUCTIONS_ROW: Name = Name::new("metadata-generation-instructions-row");
pub const INSTRUCTIONS_SHEET: Name = Name::new("metadata-generation-instructions-sheet");
pub const INSTRUCTIONS: Name = Name::new("metadata-generation-instructions-input");
pub const INSTRUCTIONS_PROBLEM: Name = Name::new("metadata-generation-instructions-error");
/// Paseo has no name for it.
pub const CANCEL_INSTRUCTIONS: Name = Name::new("metadata-generation-instructions-cancel");
pub const SAVE_INSTRUCTIONS: Name = Name::new("metadata-generation-instructions-save");

pub const TERMINAL_HOOKS_CARD: Name = Name::new("host-page-terminal-agent-hooks-card");
pub const TERMINAL_HOOKS: Name = Name::new("host-page-terminal-agent-hooks-switch");
pub const PROFILES: Name = Name::new("terminal-profiles-section");
pub const PROFILES_CARD: Name = Name::new("terminal-profiles-card");
pub const PROFILES_UNAVAILABLE: Name = Name::new("terminal-profiles-unavailable");
pub const ADD_PROFILE: Name = Name::new("terminal-profiles-add-button");
/// Paseo has this name only for a new one.
pub const PROFILE_SHEET: Name = Name::new("terminal-profile-edit-modal");
pub const PROFILE_NAME: Name = Name::new("terminal-profile-name-input");
pub const PROFILE_COMMAND: Name = Name::new("terminal-profile-command-input");
pub const PROFILE_ARGS: Name = Name::new("terminal-profile-args-input");
pub const PROFILE_ARGS_HINT: Name = Name::new("terminal-profile-args-field-hint");
pub const PROFILE_PROBLEM: Name = Name::new("terminal-profile-submit-error");
pub const CANCEL_PROFILE: Name = Name::new("terminal-profile-cancel-button");
pub const SAVE_PROFILE: Name = Name::new("terminal-profile-save-button");

pub fn profile(id: &str) -> Name {
    Name::of("terminal-profile-row", id)
}

pub fn raise_profile(id: &str) -> Name {
    Name::of("terminal-profile-move-up", id)
}

pub fn lower_profile(id: &str) -> Name {
    Name::of("terminal-profile-move-down", id)
}

pub fn edit_profile(id: &str) -> Name {
    Name::of("terminal-profile-edit", id)
}

pub fn remove_profile(id: &str) -> Name {
    Name::of("terminal-profile-remove", id)
}

pub const DAEMON_IDENTITY: Name = Name::new("host-page-identity");
pub const LOCAL_DAEMON: Name = Name::new("host-page-daemon-lifecycle-card");
pub const DAEMON_LOG_SHEET: Name = Name::new("managed-daemon-logs-dialog");
pub const DAEMON_STATUS_SHEET: Name = Name::new("daemon-cli-status-dialog");
// Paseo has no names for these.
pub const DAEMON_DOCS: Name = Name::new("local-daemon-docs");
pub const DAEMON_LOADING: Name = Name::new("local-daemon-loading");
pub const DAEMON_STATE: Name = Name::new("local-daemon-state");
pub const MANAGE_DAEMON: Name = Name::new("local-daemon-manage");
pub const KEEP_DAEMON: Name = Name::new("local-daemon-keep");
pub const COPY_LOG_PATH: Name = Name::new("local-daemon-copy-log-path");
pub const OPEN_DAEMON_LOG: Name = Name::new("local-daemon-open-log");
pub const VIEW_DAEMON_STATUS: Name = Name::new("local-daemon-view-status");
pub const STOP_DAEMON: Name = Name::new("local-daemon-stop");
pub const DAEMON_VERSION_WARNING: Name = Name::new("local-daemon-version-warning");
pub const PRINTED: Name = Name::new("local-daemon-printed");
pub const CLOSE_STATUS: Name = Name::new("daemon-cli-status-close");
pub const COPY_STATUS: Name = Name::new("daemon-cli-status-copy");
pub const RESUME_ROW: Name = Name::new("host-page-restart-recovery-card");
pub const EDIT_RESUME: Name = Name::new("host-page-restart-recovery-edit");
pub const RESUME_SWITCH: Name = Name::new("host-page-restart-recovery-switch");
pub const RESUME_SHEET: Name = Name::new("host-page-restart-recovery-sheet");
pub const RESUME_PROMPT: Name = Name::new("host-page-restart-recovery-prompt-input");
pub const RESUME_PROBLEM: Name = Name::new("host-page-restart-recovery-error");
/// Paseo has no name for it.
pub const CANCEL_RESUME: Name = Name::new("host-page-restart-recovery-cancel");
pub const SAVE_RESUME: Name = Name::new("host-page-restart-recovery-save");
pub const RELEASE_ROW: Name = Name::new("host-page-idle-runtime-cleanup-card");
pub const RELEASE_SWITCH: Name = Name::new("host-page-idle-runtime-cleanup-switch");
pub const UPDATE_CARD: Name = Name::new("host-page-update-card");
pub const UPDATE_DAEMON: Name = Name::new("host-page-update-button");
pub const UPDATE_PROBLEM: Name = Name::new("host-page-update-error");
/// Paseo has no name for it.
pub const UPDATE_DONE: Name = Name::new("host-page-update-done");
pub const RESTART_CARD: Name = Name::new("host-page-restart-card");
pub const RESTART_DAEMON: Name = Name::new("host-page-restart-button");
pub const RESTART_AND_CLOSE: Name = Name::new("host-page-restart-close-terminals-button");
pub const RESTART_PROBLEM: Name = Name::new("host-page-restart-error");

pub const PROJECT_SHEET: Name = Name::new("project-edit-sheet");
pub const PROJECT_NAME: Name = Name::new("project-edit-name");
pub const SAVE_PROJECT_NAME: Name = Name::new("project-edit-save");
/// Not in Paseo.
pub const PROJECT_ICON: Name = Name::new("project-edit-icon");
pub const CHOOSE_PROJECT_ICON: Name = Name::new("project-edit-choose-image");
pub const AUTOMATIC_PROJECT_ICON: Name = Name::new("project-edit-use-automatic");
pub const PROJECT_ICON_ADDRESS: Name = Name::new("project-edit-image-url");
/// Paseo has no name for it.
pub const CANCEL_PROJECT: Name = Name::new("project-edit-cancel");
pub const HOOKS: Name = Name::new("worktree-group");
/// Not in Paseo.
pub const UNCOMMITTED_SETUP: Name = Name::new("worktree-setup-uncommitted");
pub const SCRIPTS: Name = Name::new("scripts-group");
pub const SCRIPT_LIST: Name = Name::new("scripts-list");
pub const ADD_SCRIPT: Name = Name::new("scripts-add-button");
pub const PROMPTS: Name = Name::new("metadata-group");
pub const STALE: Name = Name::new("stale-callout");
pub const NOT_SAVED: Name = Name::new("write-failed-callout");
pub const SAVE_PROJECT: Name = Name::new("save-button");
pub const REMOVE_PROJECT_CARD: Name = Name::new("project-settings-danger-zone");
pub const REMOVE_PROJECT: Name = Name::new("project-settings-remove-button");

/// The row of a project in the list of all.
pub fn project(key: &str) -> Name {
    Name::of("project-row", key)
}

/// A field on the page of a project, such as `worktree-setup`.
pub fn project_field(what: &str) -> Name {
    Name::of(what, "input")
}

/// The part of the page with this field.
pub(crate) fn project_part(what: &str) -> Name {
    Name::of(what, "section")
}

pub(crate) fn docs(what: &str) -> Name {
    Name::of(what, "docs-link")
}

/// Paseo counts the scripts from one.
fn script_id(id: ScriptId) -> String {
    format!("script-draft-{}", id.0 + 1)
}

pub fn script(id: ScriptId) -> Name {
    Name::of("script-row", script_id(id))
}

/// What opens the menu of a script.
pub fn script_menu(id: ScriptId) -> Name {
    Name::of("script-row-menu", script_id(id))
}

pub fn edit_script(id: ScriptId) -> Name {
    Name::of("script-action", format!("{}-edit", script_id(id)))
}

pub fn remove_script(id: ScriptId) -> Name {
    Name::of("script-action", format!("{}-remove", script_id(id)))
}

pub const SCRIPT_SHEET: Name = Name::new("script-edit-modal");
pub const SCRIPT_NAME: Name = Name::new("script-edit-name");
pub const SCRIPT_COMMAND: Name = Name::new("script-edit-command");
pub const SCRIPT_SERVICE: Name = Name::new("script-edit-service-toggle");
pub const SCRIPT_CANCEL: Name = Name::new("script-edit-cancel");
pub const SCRIPT_SAVE: Name = Name::new("script-edit-save");

/// What went wrong with a field.
pub fn field_problem(field: &Name) -> Name {
    Name::of(field.as_str(), "error")
}

/// What more there is to say about a field.
pub fn field_hint(field: &Name) -> Name {
    Name::of(field.as_str(), "hint")
}

/// Around a field, as Paseo names it.
pub fn container(field: &Name) -> Name {
    Name::of(field.as_str(), "container")
}

/// One of the buttons of a message about what went wrong.
pub fn problem_action(problem: &Name, at: usize) -> Name {
    Name::of(problem.as_str(), format!("action-{at}"))
}

/// The row that opens a page.
pub fn app_page(page: AppPage) -> Name {
    Name::of("settings-section", page.id())
}

/// The row that opens a page of the host.
pub fn host_page(page: HostPage) -> Name {
    Name::of("settings-host-section", page.id())
}

/// Not in Paseo.
pub fn theme(id: &str) -> Name {
    Name::of("settings-theme", id)
}

/// Paseo gives the rest no test IDs, except for the width and the keys of Vim.
pub const INTERFACE_FONT: Name = Name::new("settings-interface-font");
pub const INTERFACE_SIZE: Name = Name::new("settings-interface-size");
pub const CONTENT_SIZE: Name = Name::new("settings-content-size");
pub const CODE_FONT: Name = Name::new("settings-code-font");
pub const CODE_SIZE: Name = Name::new("settings-code-size");
pub const CONTENT_WIDTH: Name = Name::new("content-width-options");
pub const SCROLLBACK: Name = Name::new("settings-scrollback");
pub const THOUGHTS: Name = Name::new("settings-expand-reasoning");
pub const OUTLINE: Name = Name::new("settings-chat-outline");
pub const VIM_KEYS: Name = Name::new("vim-keybindings-toggle");

pub const NOTIFICATIONS: Name = Name::new("notifications-master-switch");
pub const NOTIFICATIONS_CARD: Name = Name::new("notifications-master-card");
pub const HAPPENINGS_CARD: Name = Name::new("notifications-events-card");
pub const PLUGINS_CARD: Name = Name::new("notifications-plugins-card");
pub const PLUGIN_NOTIFICATIONS: Name = Name::new("notifications-plugins-enabled-switch");
pub const NO_PLUGINS: Name = Name::new("notifications-plugins-empty");

pub fn happening(what: Happening) -> Name {
    Name::new(match what {
        Happening::AgentPermission => "notifications-event-agentPermission-switch",
        Happening::AgentError => "notifications-event-agentError-switch",
        Happening::AgentFinished => "notifications-event-agentFinished-switch",
        Happening::TerminalNeedsInput => "notifications-event-terminalNeedsInput-switch",
        Happening::TerminalFinished => "notifications-event-terminalFinished-switch",
    })
}

pub(crate) fn plugin_notifications(id: &str) -> Name {
    Name::of("notifications-plugin-switch", id)
}

/// Around the choices of what stands above the icons at the end of the sidebar.
pub const SIDEBAR_FOOTER: Name = Name::new("sidebar-nav-section-footer");
pub const SIDEBAR_FOOTER_INFO: Name = Name::new("sidebar-nav-section-footer-info");
pub const USAGE_ROW: Name = Name::new("sidebar-nav-item-usage");
pub const SHOW_USAGE: Name = Name::new("sidebar-nav-toggle-usage");

/// Not in Paseo.
pub const APP_VERSION: Name = Name::new("settings-app-version");
/// Not in Paseo.
pub const SETUP_AGAIN: Name = Name::new("settings-setup-again");
pub const RUN_PLUGINS_ROW: Name = Name::new("settings-plugin-execution-bypass-row");
/// Not in Paseo.
pub const RUN_PLUGINS: Name = Name::new("settings-plugin-execution-bypass-switch");
pub const APP_LINKS_ROW: Name = Name::new("settings-external-app-links-row");
pub const APP_LINKS_RESET: Name = Name::new("settings-external-app-links-reset");
pub const WHATS_NEW: Name = Name::new("settings-whats-new");
pub const DIAGNOSTIC: Name = Name::new("app-diagnostic-row");
/// Not in Paseo.
pub const RUN_DIAGNOSTIC: Name = Name::new("app-diagnostic-run");
/// Not in Paseo.
pub const TEST_AUDIO: Name = Name::new("settings-test-audio");
pub const STAR: Name = Name::new("community-links-github-star");
pub const SPONSOR: Name = Name::new("community-links-sponsor");
pub const COMMUNITY: Name = Name::new("community-links-discord");

pub fn content_width(id: &str) -> Name {
    Name::of("settings-content-width", id)
}

/// All of them by the [`paseo_shortcuts::Row::id`] of the shortcut.
pub fn shortcut(id: &str) -> Name {
    Name::of("shortcut-row", id)
}

pub fn shortcut_actions(id: &str) -> Name {
    Name::of("shortcut-actions", id)
}

/// Not in Paseo.
pub const SHORTCUT_MENU: Name = Name::new("shortcut-menu");

pub fn bind_shortcut(id: &str) -> Name {
    Name::of("shortcut-bind", id)
}

pub fn clear_shortcut(id: &str) -> Name {
    Name::of("shortcut-clear", id)
}

pub fn reset_shortcut(id: &str) -> Name {
    Name::of("shortcut-reset", id)
}

pub fn shortcut_notice(id: &str) -> Name {
    Name::of("shortcut-notice", id)
}

/// Paseo gives these no test IDs.
pub const RESET_SHORTCUTS: Name = Name::new("shortcuts-reset-all");
pub const SHORTCUT_DONE: Name = Name::new("shortcut-done");
pub const SHORTCUT_CANCEL: Name = Name::new("shortcut-cancel");

/// The button that shows what is chosen.
pub fn select(id: &str) -> Name {
    Name::of("settings-select", id)
}

pub(crate) fn select_menu(id: &str) -> Name {
    Name::of("settings-select-menu", id)
}

/// One of the choices in an open menu.
pub fn answer(id: &str) -> Name {
    Name::of("settings-answer", id)
}

/// The frame of a field.
pub(crate) fn frame(field: &Name) -> Name {
    Name::of("frame", field.as_str())
}

/// The text that shows how text looks.
pub const SAMPLE: Name = Name::new("settings-preview-text");

/// A line of the code that shows how code looks.
pub fn preview(line: usize) -> Name {
    Name::of("settings-preview", line)
}

/// Tells more about a section. Not in Paseo.
pub(crate) fn info(section: &str) -> Name {
    Name::of("settings-info", section)
}

/// Tells more about a group.
pub(crate) fn info_of(group: &Name) -> Name {
    Name::of(group.as_str(), "info")
}

/// The text of something. Not in Paseo.
pub use paseo_ui::card::text_name as text;
