//! The names of the parts, which are Paseo's test IDs. Those of what is in a list end with what tells
//! it from the others.

use paseo_pull_request::Kind;
use paseo_ui::names::Name;

pub const PANEL: Name = Name::new("pr-pane");
pub const OVERVIEW: Name = Name::new("pr-pane-overview");
/// Not in Paseo.
pub const TIMELINE: Name = Name::new("pr-pane-timeline");
pub const SEPARATOR: Name = Name::new("pr-pane-split-handle");
pub const SEPARATOR_LINE: Name = Name::new("pr-pane-split-handle-highlight");

pub const TOOLBAR: Name = Name::new("pr-pane-toolbar");
pub const VIEW: Name = Name::new("pr-pane-view-pr");
pub const REFRESH: Name = Name::new("pr-pane-refresh");
/// Not in Paseo, where it has no name.
pub const REFRESHING: Name = Name::new("pr-pane-refresh-spinner");
/// In Paseo only the text in it has a name.
pub const TITLE: Name = Name::new("pr-pane-title");
pub const STATE: Name = Name::new("pr-pane-state");
pub const APPROVALS: Name = Name::new("pr-pane-approvals");

pub const CHECKS: Name = Name::new("pr-pane-checks");
/// In Paseo only the second line in it has a name.
pub const CHECK_SUMMARY: Name = Name::new("pr-pane-check-summary");
pub const PIPELINE: Name = Name::new("pr-pane-pipeline-link");
/// These are not in Paseo, where they have only labels.
pub const JOBS: Name = Name::new("pr-pane-pipeline");
pub const JOBS_SAY: Name = Name::new("pr-pane-pipeline-message");
pub const ACTIVITY: Name = Name::new("pr-pane-activity");
pub const ADD_ALL: Name = Name::new("pr-pane-add-all-to-chat");
pub const NO_ACTIVITY: Name = Name::new("pr-pane-no-activity");
pub const MENU: Name = Name::new("pr-pane-activity-menu");
pub const MENU_CHAT: Name = Name::new("pr-pane-activity-menu-add");
pub const MENU_COPY: Name = Name::new("pr-pane-activity-menu-copy");
pub const MENU_OPEN: Name = Name::new("pr-pane-activity-menu-open");

pub const LOADING: Name = Name::new("pr-pane-skeleton");
pub const ACTIVITY_LOADING: Name = Name::new("pr-pane-activity-skeleton");
pub const FAILED: Name = Name::new("pr-pane-error");
pub const RETRY: Name = Name::new("pr-pane-error-retry");
pub const EMPTY: Name = Name::new("pull-request-empty-state");

pub fn group(kind: Kind) -> Name {
    Name::of("pr-pane-check-group", kind.id())
}

pub fn check(place: impl std::fmt::Display) -> Name {
    Name::of("pr-pane-check-row", place)
}

pub fn check_for_chat(place: impl std::fmt::Display) -> Name {
    Name::of("pr-pane-check-add", place)
}

/// A small count over the jobs of a pipeline.
pub fn job_count(kind: Kind) -> Name {
    Name::of("pr-pane-pipeline", kind.id())
}

pub fn job(place: impl std::fmt::Display) -> Name {
    Name::of("pr-pane-pipeline-job", place)
}

/// The box of a message, a review or a thread.
pub fn card(id: &str) -> Name {
    Name::of("pr-pane-activity-row", id)
}

/// Its first line.
pub fn header(id: &str) -> Name {
    Name::of("pr-pane-activity-header", id)
}

/// The button of the menu, which can only be seen under a mouse.
pub fn actions(id: &str) -> Name {
    Name::of("pr-pane-activity-actions", id)
}

pub fn for_chat(id: &str) -> Name {
    Name::of("pr-pane-activity-add", id)
}
