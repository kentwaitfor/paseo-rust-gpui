//! The names of what is drawn here. They are Paseo's test IDs.

use paseo_ui::names::Name;
use paseo_workspaces::Launch;

pub const PAGE: Name = Name::new("workspace-new-tab-panel");
/// What the tab can become, without the archived agents.
pub const LIST: Name = Name::new("workspace-new-tab-launchers");
/// Not in Paseo, where it has no name.
pub(crate) const SCROLL: Name = Name::new("workspace-new-tab-scroll");
pub const EDIT_PROFILES: Name = Name::new("workspace-new-tab-edit-terminal-profiles");
pub const ARCHIVED: Name = Name::new("workspace-new-tab-archived-group");
pub const SHOW_ALL_ARCHIVED: Name = Name::new("workspace-new-tab-archived-show-all");

pub fn launch(launch: Launch) -> Name {
    Name::new(match launch {
        Launch::Agent => "workspace-new-tab-agent",
        Launch::Terminal => "workspace-new-tab-terminal",
        Launch::Changes => "workspace-new-tab-changes",
        Launch::Diff => "workspace-new-tab-diff",
        Launch::Files => "workspace-new-tab-files",
        Launch::Browser => "workspace-new-tab-browser",
        Launch::PullRequest => "workspace-new-tab-pull-request",
    })
}

pub fn profile(id: &str) -> Name {
    Name::of("workspace-new-tab", format_args!("terminal-profile:{id}"))
}

pub fn archived_agent(id: &str) -> Name {
    Name::of("workspace-new-tab-archived", id)
}
