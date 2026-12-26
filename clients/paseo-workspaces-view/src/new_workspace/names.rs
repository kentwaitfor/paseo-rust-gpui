//! Paseo's test IDs on the page for a new workspace.

use paseo_ui::names::Name;
use paseo_workspaces::ProjectKey;

pub const FIELDS: Name = Name::new("new-workspace-ref-picker-row");

pub const PROJECT: Name = Name::new("new-workspace-project-picker-trigger");
pub const PROJECTS: Name = Name::new("new-workspace-project-picker");
pub const NO_PROJECT: Name = Name::new("new-workspace-project-picker-no-project");
pub const ADD_PROJECT: Name = Name::new("new-workspace-project-picker-add-project");

pub const HOST: Name = Name::new("host-picker-trigger");
pub const HOSTS: Name = Name::new("new-workspace-host-picker");
pub const HOST_ICON: Name = Name::new("host-status-icon");
pub const HOST_DOT: Name = Name::new("host-status-icon-dot");
pub const ADD_HOST: Name = Name::new("new-workspace-host-picker-add-host");

pub const PLACE: Name = Name::new("workspace-create-isolation-trigger");
pub const PLACES: Name = Name::new("workspace-create-isolation");
pub const LOCAL: Name = Name::new("workspace-create-isolation-local");
pub const NEW_WORKTREE: Name = Name::new("workspace-create-isolation-worktree");
pub const EXISTING_WORKTREE: Name = Name::new("workspace-create-isolation-existing");

pub const WORKTREE: Name = Name::new("new-workspace-worktree-picker-trigger");
pub const WORKTREES: Name = Name::new("new-workspace-worktree-picker");

pub const BASE: Name = Name::new("new-workspace-ref-picker-trigger");
pub const BASES: Name = Name::new("new-workspace-ref-picker");
pub const KINDS: Name = Name::new("new-workspace-ref-picker-tabs");
pub const BRANCHES: Name = Name::new("new-workspace-ref-picker-tab-branches");
pub const CHANGES: Name = Name::new("new-workspace-ref-picker-tab-pull-requests");
pub const ACTIONS: Name = Name::new("new-workspace-ref-picker-action");
pub const BRANCH_OFF: Name = Name::new("new-workspace-ref-picker-branch-off");
pub const CHECK_OUT: Name = Name::new("new-workspace-ref-picker-checkout");

pub const LAUNCH: Name = Name::new("new-workspace-launch-trigger");
pub const LAUNCHES: Name = Name::new("new-workspace-launch-menu");
pub const CHAT: Name = Name::new("new-workspace-launch-option-chat");
/// A terminal with nothing but a shell.
pub const SHELL: Name = Name::new("new-workspace-launch-option-blank");
pub const MANAGE_PROFILES: Name = Name::new("new-workspace-launch-manage-profiles");

/// A terminal with this profile.
pub fn launch(profile: &str) -> Name {
    Name::of("new-workspace-launch-option", profile)
}

pub fn project(key: &ProjectKey) -> Name {
    Name::of("new-workspace-project-picker-option", key)
}

pub fn host(id: &str) -> Name {
    Name::of("new-workspace-host-picker-option", id)
}

pub fn worktree(name: &str) -> Name {
    Name::of("new-workspace-worktree-picker-option", name)
}

pub fn branch(label: &str) -> Name {
    Name::of("new-workspace-ref-picker-branch", label)
}

pub fn change(number: i64) -> Name {
    Name::of("new-workspace-ref-picker-pr", number)
}
