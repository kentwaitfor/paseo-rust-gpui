//! The names of interface elements, by which tests find them.
//!
//! They are Paseo's test IDs, so that its interface tests can find the same things here.

#[cfg(all(feature = "measure", not(target_family = "wasm")))]
use gpui::StatefulInteractiveElement;
use gpui::{Element, InteractiveElement, SharedString, Stateful};

/// The name of an element.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Name(SharedString);

impl Name {
    pub const fn new(name: &'static str) -> Self {
        Self(SharedString::new_static(name))
    }

    /// The name of one of several alike, such as a row of a list.
    pub fn of(kind: &str, id: impl std::fmt::Display) -> Self {
        Self(format!("{kind}-{id}").into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn shared(&self) -> SharedString {
        self.0.clone()
    }
}

pub const STARTUP_SPLASH: Name = Name::new("startup-splash");
/// Not in Paseo, where it has no name.
pub const QUITTING: Name = Name::new("quitting");

pub const WELCOME: Name = Name::new("welcome-screen");
pub const WELCOME_SCAN: Name = Name::new("welcome-scan-qr");
pub const WELCOME_DIRECT: Name = Name::new("welcome-direct-connection");
pub const WELCOME_SSH: Name = Name::new("welcome-remote-ssh");
pub const WELCOME_PASTE: Name = Name::new("welcome-paste-pairing-link");
pub const WELCOME_SETTINGS: Name = Name::new("welcome-open-settings");
/// Not in Paseo, where it has no name.
pub const WELCOME_SITE: Name = Name::new("welcome-site");

/// A picture that covers the window.
pub const MERMAID_PICTURE: Name = Name::new("mermaid-viewport");
pub const MERMAID_LARGER: Name = Name::new("mermaid-fullscreen");
pub const MERMAID_WINDOW: Name = Name::new("mermaid-fullscreen-viewport");
pub const MERMAID_CLOSE: Name = Name::new("mermaid-fullscreen-close");
/// These have only labels in Paseo.
pub const MERMAID_SOURCE: Name = Name::new("mermaid-view-source");
pub const MERMAID_DIAGRAM: Name = Name::new("mermaid-view-diagram");

pub const LIGHTBOX: Name = Name::new("attachment-lightbox-backdrop");
pub const LIGHTBOX_PICTURE: Name = Name::new("attachment-lightbox");
pub const LIGHTBOX_CLOSE: Name = Name::new("attachment-lightbox-close");
pub const LIGHTBOX_TOOLBAR: Name = Name::new("zoomable-viewport-toolbar");
// Not in Paseo, where they have no names.
pub const LIGHTBOX_LARGER: Name = Name::new("lightbox-larger");
pub const LIGHTBOX_SMALLER: Name = Name::new("lightbox-smaller");
pub const LIGHTBOX_RESET: Name = Name::new("lightbox-reset");
pub const LIGHTBOX_BESIDE: Name = Name::new("lightbox-beside");
pub const LIGHTBOX_BROKEN: Name = Name::new("lightbox-broken");

pub const COMPACT_SHELL: Name = Name::new("compact-shell");
pub const WIDE_SHELL: Name = Name::new("wide-shell");
pub const MENU_BUTTON: Name = Name::new("menu-button");
/// Not in Paseo, where each screen names its own.
pub const HEADER: Name = Name::new("screen-header");

pub const SIDEBAR: Name = Name::new("agent-list-panel");
pub const EXPLORER: Name = Name::new("workspace-explorer-sidebar");
pub const EXPLORER_BACKDROP: Name = Name::new("file-explorer-backdrop");
pub const EXPLORER_RESIZE_HANDLE: Name = Name::new("workspace-explorer-sidebar-resize-handle");
pub const EXPLORER_TOGGLE: Name = Name::new("workspace-explorer-toggle");
/// Paseo has the same name for it as for the button in the header below it.
pub const EXPLORER_CLOSE: Name = Name::new("workspace-explorer-close");
pub const SIDEBAR_BACKDROP: Name = Name::new("agent-list-backdrop");
pub const SIDEBAR_RESIZE_HANDLE: Name = Name::new("left-sidebar-resize-handle");
pub const SIDEBAR_LOGO: Name = Name::new("sidebar-phone-logo");
pub const SIDEBAR_TOP_CAPSULE: Name = Name::new("sidebar-phone-top-capsule");
pub const SIDEBAR_CLOSE: Name = Name::new("sidebar-close");
pub const SIDEBAR_SEARCH: Name = Name::new("sidebar-search");
pub const SIDEBAR_NEW_WORKSPACE: Name = Name::new("sidebar-global-new-workspace");
pub const SIDEBAR_DISPLAY: Name = Name::new("sidebar-display-preferences-menu");
pub const SIDEBAR_WORKSPACES: Name = Name::new("sidebar-workspaces-section-header");
pub const SIDEBAR_FOOTER: Name = Name::new("sidebar-footer");
pub const SIDEBAR_FOOTER_LINE: Name = Name::new("sidebar-footer-bottom-line");
pub const SIDEBAR_USAGE: Name = Name::new("sidebar-usage");
pub const SIDEBAR_USAGE_ICON: Name = Name::new("sidebar-usage-icon");
pub const SIDEBAR_ADD_PROJECT: Name = Name::new("sidebar-add-project");
pub const SIDEBAR_HOSTS: Name = Name::new("sidebar-hosts-trigger");
pub const SIDEBAR_SCHEDULES: Name = Name::new("sidebar-schedules");
pub const SIDEBAR_ARCHIVED: Name = Name::new("sidebar-archived");
pub const SIDEBAR_HELP: Name = Name::new("sidebar-help");
pub const SIDEBAR_FOOTER_OVERFLOW: Name = Name::new("sidebar-footer-overflow");
pub const SIDEBAR_SETTINGS: Name = Name::new("sidebar-settings");
pub const SIDEBAR_MORE: Name = Name::new("sidebar-more");
pub const SIDEBAR_FLOATING_BAR: Name = Name::new("sidebar-floating-bar");

// The original has only the first of these.
pub const WINDOW_BUTTONS: Name = Name::new("desktop-window-controls");
pub const WINDOW_MINIMIZE: Name = Name::new("window-minimize");
pub const WINDOW_MAXIMIZE: Name = Name::new("window-maximize");
pub const WINDOW_CLOSE: Name = Name::new("window-close");

pub const SCROLLBAR: Name = Name::new("workspace-overlay-scrollbar");
pub const SCROLLBAR_GRAB: Name = Name::new("workspace-overlay-scrollbar-grab");

pub const DIFFS: Name = Name::new("git-diff-scroll");

/// Starts a comment on a line. Not in Paseo, where it has only a label.
pub const DIFF_COMMENT: Name = Name::new("review-comment-add");

/// The bar with a file's name, in a page of changes.
pub fn diff_header(file: usize) -> Name {
    Name(format!("diff-file-{file}-toggle").into())
}
pub const DROP_BACKDROP: Name = Name::new("file-drop-backdrop");

/// Not in Paseo.
pub const TAB_HEADER: Name = Name::new("sheet-tab-header");
pub const TAB_BODY: Name = Name::new("sheet-tab-body");
pub const SHEET_SUBTITLE: Name = Name::new("sheet-subtitle");
/// Not in Paseo, where it has only a label.
pub const SHEET_BACK: Name = Name::new("sheet-header-back");
pub const SHEET_CLOSE: Name = Name::new("sheet-close");
/// The bar by which a finger moves a sheet. Not in Paseo either.
pub const SHEET_HANDLE: Name = Name::new("sheet-handle");

/// Gives an element its name.
pub trait Named: InteractiveElement + Element {
    fn named(self, name: Name) -> Stateful<Self> {
        #[cfg(all(feature = "measure", not(target_family = "wasm")))]
        if let Some(place) = crate::measure::drawn(&name) {
            return self.id(name.0).track_scroll(&place);
        }
        self.debug_selector(|| name.0.to_string()).id(name.0)
    }
}

impl<E: InteractiveElement + Element> Named for E {}
