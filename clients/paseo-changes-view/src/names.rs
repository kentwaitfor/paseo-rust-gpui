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

pub const EDITOR: Name = Name::new("inline-review-editor");
pub const EDITOR_FRAME: Name = Name::new("inline-review-editor-input-container");
pub const EDITOR_INPUT: Name = Name::new("inline-review-editor-input");
pub const EDITOR_CANCEL: Name = Name::new("inline-review-editor-cancel");
pub const EDITOR_SAVE: Name = Name::new("inline-review-editor-save");
pub const COMMENT_SHEET: Name = Name::new("review-comment-sheet");
/// These are not in Paseo, where they have only labels.
pub const SHEET_FRAME: Name = Name::new("review-comment-sheet-input-container");
pub const SHEET_INPUT: Name = Name::new("review-comment-sheet-input");
pub const SHEET_CANCEL: Name = Name::new("review-comment-sheet-cancel");
pub const SHEET_SAVE: Name = Name::new("review-comment-sheet-save");
pub const FEEDBACK: Name = Name::new("review-feedback");
pub const FEEDBACK_MENU: Name = Name::new("review-feedback-agents");
pub const FEEDBACK_NOTICE: Name = Name::new("review-feedback-notice");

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

pub const JUMP: Name = Name::new("changes-jump-to-file");
pub const JUMP_SHEET: Name = Name::new("changes-jump-to-file-sheet");

pub const REPOSITORY: Name = Name::new("changes-repository-header");
pub const BRANCH: Name = Name::new("changes-branch-switcher");
/// Not in Paseo, where the lists have no names of their own.
pub const BRANCHES: Name = Name::new("changes-branches");
pub const BRANCHES_FAILED: Name = Name::new("changes-branches-error");
pub const BASE: Name = Name::new("workspace-base-branch-trigger");
pub const BASES: Name = Name::new("workspace-base-branches");
pub const BASE_FAILED: Name = Name::new("workspace-base-branch-error");
/// Not in Paseo, where it has only a label.
pub const BASES_AGAIN: Name = Name::new("workspace-base-branch-retry");
pub const BASE_RUNNING: Name = Name::new("workspace-base-branch-spinner");
pub const REQUEST: Name = Name::new("changes-open-pull-request");
pub const REQUEST_OUTSIDE: Name = Name::new("changes-open-pull-request-external");
pub const SETUP: Name = Name::new("forge-setup-callout");
/// Not in Paseo, where it has no name.
pub const REQUEST_PROBLEM: Name = Name::new("changes-pull-request-error");

pub const COMMITS: Name = Name::new("commits-section-header");
pub const COMMITS_LOADING: Name = Name::new("commits-section-skeleton");
pub const NO_COMMITS: Name = Name::new("commits-section-no-workspace-commits");
pub const COMMITS_FAILED: Name = Name::new("commits-section-error");
/// These two are not in Paseo.
pub const COMMIT_LIST: Name = Name::new("commits-section-list");
pub const COMMIT_COUNT: Name = Name::new("commits-section-count");

pub const ONE_COMMIT: Name = Name::new("commit-diff-panel");
pub const COMMIT_BAR: Name = Name::new("commit-diff-header");
pub const COMMIT_LAYOUT: Name = Name::new("commit-diff-toggle-layout");
pub const COMMIT_UNSUPPORTED: Name = Name::new("commit-diff-capability-missing");
pub const COMMIT_FAILED: Name = Name::new("commit-diff-error");
pub const COMMIT_LOADING: Name = Name::new("commit-diff-loading");
pub const COMMIT_EMPTY: Name = Name::new("commit-diff-empty");
/// Not in Paseo, where it has no name.
pub const COMMIT_NO_FOLDER: Name = Name::new("commit-diff-no-folder");

pub fn commit(short_sha: &str) -> Name {
    Name::of("commit-row", short_sha)
}
