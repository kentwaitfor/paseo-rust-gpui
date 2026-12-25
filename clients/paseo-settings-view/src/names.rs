//! The names of what this crate draws. They are Paseo's test IDs, except where it says so.

use paseo_ui::names::Name;

use crate::page::{AppPage, HostPage};

/// Not in Paseo.
pub const SETTINGS: Name = Name::new("settings-screen");
pub const LIST: Name = Name::new("settings-sidebar");
pub const LIST_BODY: Name = Name::new("settings-sidebar-scroll-body");
pub const BACK_TO_WORKSPACE: Name = Name::new("settings-back-to-workspace");
pub const BACK: Name = Name::new("header-back-button");
pub const HOST: Name = Name::new("settings-host-picker");
pub const HOST_ICON: Name = Name::new("host-status-icon");
pub const HOST_DOT: Name = Name::new("host-status-icon-dot");
pub const ADD_HOST: Name = Name::new("settings-add-host");

pub const DETAIL: Name = Name::new("settings-detail-pane");
pub const DETAIL_TITLE: Name = Name::new("settings-detail-header-title");
pub const DETAIL_BODY: Name = Name::new("settings-detail-scroll-body");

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

/// The text of something. Not in Paseo.
pub fn text(what: &str) -> Name {
    Name::of("settings-text", what)
}
