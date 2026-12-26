//! Paseo's test IDs. Those that it has no name for are at the end.

use paseo_ui::names::Name;
use paseo_usage::{Pin, Pinned, ReportId};

pub const DIALOG: Name = Name::new("usage-modal");
pub const DIALOG_BODY: Name = Name::new("usage-modal-body");
/// Of the settings.
pub const SECTION: Name = Name::new("usage-card");

pub const NOTICE: Name = Name::new("usage-notice");
pub const TROUBLE: Name = Name::new("usage-login-error");
pub const REFRESH_TROUBLE: Name = Name::new("usage-refresh-error");
pub const FRESHNESS: Name = Name::new("usage-freshness");

pub const REFRESH_ALL: Name = Name::new("usage-refresh-all");
pub const OPTIONS: Name = Name::new("usage-options-menu");
pub const OPTIONS_MENU: Name = Name::new("usage-options-surface");
pub const OPTIONS_HOST: Name = Name::new("usage-options-host");
pub const OPTIONS_SOURCES: Name = Name::new("usage-options-sources");
pub const OPTIONS_FIELDS: Name = Name::new("usage-options-fields");
pub const IN_SIDEBAR: Name = Name::new("usage-show-in-sidebar");
pub const DISPLAY_AS: Name = Name::new("usage-display-as");
pub const DISPLAY_USED: Name = Name::new("usage-display-used");
pub const DISPLAY_REMAINING: Name = Name::new("usage-display-remaining");

pub const ALL_HIDDEN: Name = Name::new("usage-all-hidden");
pub const CHOOSE_SOURCES: Name = Name::new("usage-choose-sources");

pub const SKELETON: Name = Name::new("sidebar-usage-skeleton");

pub fn host(id: &str) -> Name {
    Name::of("usage-host", id)
}

pub fn host_choice(id: &str) -> Name {
    Name::of("usage-options-host", id)
}

pub fn source_choice(id: &ReportId) -> Name {
    Name::of("usage-source-toggle", id)
}

pub fn report(id: &ReportId) -> Name {
    Name::of("usage-report", id)
}

pub fn pin(pin: &Pin) -> Name {
    let source = &pin.source;
    match &pin.what {
        Pinned::Window(id) => Name::of("usage-pin", format!("{source}-{id}")),
        Pinned::Balance(id) => Name::of("usage-pin", format!("{source}-balance-{id}")),
    }
}

/// The original has the same name for those of all cards.
pub fn refresh(id: &ReportId) -> Name {
    Name::of("usage-refresh", id)
}

/// As [`refresh`].
pub fn grip(id: &ReportId) -> Name {
    Name::of("usage-card-drag-handle", id)
}

/// As [`refresh`]. The original's says whether it is pinned.
pub(crate) fn pin_mark(row: &Name) -> Name {
    Name::of(row.as_str(), "glyph")
}

/// As [`refresh`].
pub fn summary_source(id: &ReportId) -> Name {
    Name::of("sidebar-usage-source", id)
}

/// As [`refresh`].
pub fn summary_error(id: &ReportId) -> Name {
    Name::of("sidebar-usage-error", id)
}

pub const TURN_ON: Name = Name::new("usage-turn-on");
pub const TURN_ON_TROUBLE: Name = Name::new("usage-turn-on-error");
pub const CHECK_USAGE: Name = Name::new("usage-check");
pub const CHECK_USAGE_TROUBLE: Name = Name::new("usage-check-error");
pub const MESSAGE: Name = Name::new("usage-message");
pub const TROUBLE_ALL: Name = Name::new("usage-error");
pub const TRY_AGAIN: Name = Name::new("usage-retry");
pub const REFRESH_ALL_TROUBLE: Name = Name::new("usage-refresh-all-error");
