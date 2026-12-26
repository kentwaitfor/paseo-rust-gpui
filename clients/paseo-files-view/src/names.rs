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

/// A file that is open.
pub const FILE: Name = Name::new("workspace-file-pane");
pub const FILE_BAR: Name = Name::new("file-panel-bar");
pub const FILE_LOADING: Name = Name::new("file-preview-loading");
pub const FILE_TOO_LARGE: Name = Name::new("file-source-too-large");
pub const FILE_VIEWS: Name = Name::new("file-preview-mode");
pub const FILE_PREVIEW: Name = Name::new("file-mode-preview");
pub const FILE_SOURCE: Name = Name::new("file-mode-source");
pub const EDITOR: Name = Name::new("file-source-editor");
pub const PICTURE: Name = Name::new("image-file-preview");
pub const MARKDOWN: Name = Name::new("markdown-preview-frame");
pub const FRONT_MATTER: Name = Name::new("markdown-front-matter");
pub const HTML: Name = Name::new("file-html-preview");
/// These are not in Paseo either.
pub const FILE_SIZE: Name = Name::new("file-size");
pub const FILE_LINES: Name = Name::new("file-lines");
pub const FILE_CURSOR: Name = Name::new("file-cursor");
pub const FILE_MESSAGE: Name = Name::new("file-message");
pub const FILE_RETRY: Name = Name::new("file-retry");
pub const FILE_DOWNLOAD: Name = Name::new("file-download");
pub const MARKDOWN_SCROLL: Name = Name::new("markdown-preview-scroll");
pub const FILE_CONFLICT: Name = Name::new("file-conflict-alert");
// Paseo has no names for these.
pub const FILE_STATUS: Name = Name::new("file-editor-status");
pub const FILE_VIM_MODE: Name = Name::new("file-editor-vim-mode");
pub const FILE_SAVING: Name = Name::new("file-editor-saving");
pub const FILE_OVERWRITE: Name = Name::new("file-overwrite");
pub const FILE_RELOAD: Name = Name::new("file-reload");
/// Not in Paseo, where it has only a label.
pub const FILE_FIND: Name = Name::new("file-find");

/// A row that asks for a line. There can be several, and the first one is 0. Its parts have names that begin with this
/// one.
pub fn file_line(id: usize) -> Name {
    Name::of("file-go-to-line", id)
}

pub fn file_line_field(id: usize) -> Name {
    Name::of(file_line(id).as_str(), "field")
}

pub fn file_line_go(id: usize) -> Name {
    Name::of(file_line(id).as_str(), "go")
}

pub fn file_line_close(id: usize) -> Name {
    Name::of(file_line(id).as_str(), "close")
}
