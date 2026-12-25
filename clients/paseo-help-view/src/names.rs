//! What tests and screen readers find these elements by.

use paseo_ui::names::Name;

pub const HELP_MENU: Name = Name::new("sidebar-help-menu");
pub const SHORTCUTS: Name = Name::new("sidebar-help-shortcuts");
pub const WHATS_NEW: Name = Name::new("sidebar-help-changelog");
pub const RUN_DIAGNOSTICS: Name = Name::new("sidebar-help-diagnostics");
pub const DISCORD: Name = Name::new("sidebar-help-discord");
pub const ISSUE: Name = Name::new("sidebar-help-github");
pub const APP_VERSION: Name = Name::new("sidebar-help-version");

/// With what finds no room in the footer.
pub const REST_MENU: Name = Name::new("sidebar-footer-overflow-menu");

pub const MORE_MENU: Name = Name::new("sidebar-more-sheet");
pub const ARCHIVED: Name = Name::new("sidebar-more-archived");

pub const DIAGNOSTICS: Name = Name::new("app-diagnostic-sheet");
pub const REPORT: Name = Name::new("app-diagnostic-report");
pub const COPY: Name = Name::new("app-diagnostic-copy");
pub const REFRESH: Name = Name::new("app-diagnostic-refresh");

/// The version of a host's daemon in the menu.
pub fn host_version(id: &str) -> Name {
    Name::of("sidebar-help-host-version", id)
}

/// How far the report is with one part.
pub fn progress(part: &str) -> Name {
    Name::of("app-diagnostic-progress", part)
}
