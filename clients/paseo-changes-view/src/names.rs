//! The names of the parts, which are Paseo's test IDs.

use paseo_git_actions::Action;
use paseo_ui::names::Name;

pub const TREE: Name = Name::new("changes-file-tree");
pub const RAIL: Name = Name::new("changes-tree-rail");

pub const TOOLBAR: Name = Name::new("changes-header");
pub const MODE: Name = Name::new("changes-diff-status-trigger");
pub const MODE_MENU: Name = Name::new("changes-diff-status-menu");
pub const MODE_ALL: Name = Name::new("changes-diff-mode-all");
pub const MODE_UNCOMMITTED: Name = Name::new("changes-diff-mode-uncommitted");
pub const MODE_COMMITTED: Name = Name::new("changes-diff-mode-committed");
pub const COUNTS: Name = Name::new("changes-selected-diff-stat");
pub const TOGGLE_TREE: Name = Name::new("changes-toggle-tree");
pub const REFRESH: Name = Name::new("changes-refresh");
pub const OPTIONS: Name = Name::new("changes-options-menu");
pub const OPTIONS_MENU: Name = Name::new("changes-options-menu-content");
pub const OPEN_TAB: Name = Name::new("changes-open-tab");
pub const COLLAPSE_ALL: Name = Name::new("changes-toggle-collapse-all");
pub const LAYOUT: Name = Name::new("changes-toggle-layout");
pub const SPACES: Name = Name::new("changes-toggle-whitespace");
pub const WRAP: Name = Name::new("changes-toggle-wrap-lines");
pub const INLINE: Name = Name::new("changes-toggle-inline-diff");

pub const NOT_GIT: Name = Name::new("changes-not-git");
pub const TOO_LARGE: Name = Name::new("diff-too-large");
pub const SWITCH: Name = Name::new("changes-empty-switch-mode");
/// Not in Paseo, where it has only a label.
pub const LOADING: Name = Name::new("changes-loading");
pub const MESSAGE: Name = Name::new("changes-message");

pub const TEXT_MENU: Name = Name::new("diff-source-context-menu");
pub const COPY: Name = Name::new("diff-source-copy-selection");
pub const COPY_LINE: Name = Name::new("diff-source-copy-line");
pub const SELECT_ALL: Name = Name::new("diff-source-select-all");

/// A row of the tree. Its parts have names that begin with this one.
pub fn folder(path: &str) -> Name {
    Name::of("diff-folder", path)
}

pub fn file(index: usize) -> Name {
    Name::of("diff-tree-file", index)
}

/// The header of a file in the page of changes.
pub fn header(index: usize) -> Name {
    Name::of("diff-file", index)
}

pub const GIT_FIRST: Name = Name::new("changes-primary-cta");
pub const GIT_ARROW: Name = Name::new("changes-primary-cta-caret");
pub const GIT_MENU: Name = Name::new("changes-primary-cta-menu");
pub const GIT_OPENS_MENU: Name = Name::new("changes-actions-menu-trigger");
/// Not in Paseo, where it has only a label.
pub const GIT_RUNNING: Name = Name::new("changes-primary-cta-spinner");

pub fn git_item(action: Action) -> Name {
    match action {
        Action::Archive => Name::new("workspace-archive-action"),
        other => Name::of("changes-menu", other.id()),
    }
}
