//! The names of the parts, which are Paseo's test IDs.

use paseo_ui::names::Name;

pub const HEADER: Name = Name::new("files-pane-header");
pub const SORT: Name = Name::new("files-sort-trigger");
pub const NEW_FILE: Name = Name::new("files-new-file");
pub const NEW_FOLDER: Name = Name::new("files-new-folder");
pub const HIDDEN: Name = Name::new("files-hidden-toggle");
pub const REFRESH: Name = Name::new("files-refresh");
pub const SEARCH: Name = Name::new("files-filter-input");
pub const SEARCH_CLEAR: Name = Name::new("files-filter-clear");
pub const EMPTY_AREA: Name = Name::new("files-empty-area");
pub const TREE: Name = Name::new("file-explorer-tree-scroll");
pub const FOUND: Name = Name::new("file-filter-results");
pub const NAME: Name = Name::new("file-explorer-name-input");
pub const NAME_ROW: Name = Name::new("file-explorer-draft-row");
/// These are not in Paseo, where they have no names.
pub const MESSAGE: Name = Name::new("files-message");
pub const LOADING: Name = Name::new("files-loading");
pub const BACK: Name = Name::new("files-back");
pub const RETRY: Name = Name::new("files-retry");

/// A row of the tree. Its parts have names that begin with this one.
pub fn row(at: usize) -> Name {
    Name::of("file-explorer-row", at)
}

/// A row of what was found.
pub fn found(at: usize) -> Name {
    Name::of("file-filter-row", at)
}

/// What turns next to a folder whose files are on their way.
pub(crate) fn loading(row: &Name) -> Name {
    Name::of(row.as_str(), "loading")
}
