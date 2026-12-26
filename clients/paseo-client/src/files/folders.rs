//! What is known of the folders of a workspace, for a view that shows them as a tree.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use paseo_protocol::{
    DirectorySuggestionsRequest, DirectorySuggestionsRequestMatchMode,
    DirectorySuggestionsResponsePayload, DirectorySuggestionsResponsePayloadEntriesItem,
    FileEntryCreateRequest, FileEntryCreateRequestKind, FileEntryDeleteRequest,
    FileEntryDuplicateRequest, FileEntryRenameRequest, SessionOutboundMessage,
};

use super::{Folder, refused};
use crate::questions::{Ask, Failure, Question};

/// The path of the workspace itself.
pub const ROOT: &str = ".";

/// The folders that were listed so far.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Folders {
    /// By the paths that the daemon gives them.
    known: BTreeMap<String, Arc<Folder>>,
    loading: Option<String>,
    problem: Option<Failure>,
    round: Round,
}

/// Answers from before [`Folders::forget_all_but`] do not count after it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Round(u64);

/// What became of a question for a folder.
#[derive(Debug, Clone, PartialEq)]
pub enum Listed {
    Folder(Arc<Folder>),
    Failed(Failure),
    /// All was asked for again in the meantime.
    Outdated,
}

impl Folders {
    pub fn get(&self, path: &str) -> Option<&Arc<Folder>> {
        self.known.get(path)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<Folder>> {
        self.known.values()
    }

    /// The folder that was asked for last, until any answer comes.
    pub fn loading(&self) -> Option<&str> {
        self.loading.as_deref()
    }

    /// Why the last answer was none.
    pub fn problem(&self) -> Option<&Failure> {
        self.problem.as_ref()
    }

    /// Somebody asks the daemon for a folder. The answer goes to [`Folders::answered`].
    pub fn asked(&mut self, path: &str) -> Round {
        self.loading = Some(path.to_owned());
        self.problem = None;
        self.round
    }

    pub fn answered(&mut self, round: Round, answer: Result<Folder, Failure>) -> Listed {
        if round != self.round {
            return Listed::Outdated;
        }
        self.loading = None;
        match answer {
            Ok(folder) => {
                let folder = Arc::new(folder);
                self.problem = None;
                self.known.insert(folder.path.clone(), Arc::clone(&folder));
                Listed::Folder(folder)
            }
            Err(failure) => {
                self.problem = Some(failure.clone());
                Listed::Failed(failure)
            }
        }
    }

    /// Forgets the folders that nobody has open, before the others are asked for again.
    pub fn forget_all_but(&mut self, paths: &BTreeSet<String>) {
        self.round.0 += 1;
        self.known.retain(|path, _| paths.contains(path));
        self.loading = None;
        self.problem = None;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Folder,
}

/// What a user does with a file or a folder. All paths are from the workspace on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Create {
        folder: String,
        name: String,
        kind: EntryKind,
    },
    Rename {
        path: String,
        name: String,
    },
    Duplicate(String),
    Delete(String),
}

/// Why nothing changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotChanged {
    /// The daemon refused, and may say why.
    #[error("{}", .0.as_deref().unwrap_or("the daemon refused"))]
    Refused(Option<String>),
    #[error(transparent)]
    Failed(#[from] Failure),
}

impl Change {
    /// The folder that is another one afterwards.
    pub fn folder(&self) -> &str {
        match self {
            Self::Create { folder, .. } => folder,
            Self::Rename { path, .. } | Self::Duplicate(path) | Self::Delete(path) => {
                match path.rsplit_once('/') {
                    Some((folder, _)) if !folder.is_empty() => folder,
                    _ => ROOT,
                }
            }
        }
    }

    pub fn question(&self, workspace: &str) -> Question {
        let (cwd, request_id) = (workspace.to_owned(), String::new());
        match self.clone() {
            Self::Create { folder, name, kind } => FileEntryCreateRequest {
                r#type: Default::default(),
                cwd,
                parent_path: folder,
                name,
                kind: match kind {
                    EntryKind::File => FileEntryCreateRequestKind::File,
                    EntryKind::Folder => FileEntryCreateRequestKind::Directory,
                },
                request_id,
            }
            .into(),
            Self::Rename { path, name } => FileEntryRenameRequest {
                r#type: Default::default(),
                cwd,
                path,
                name,
                request_id,
            }
            .into(),
            Self::Duplicate(path) => FileEntryDuplicateRequest {
                r#type: Default::default(),
                cwd,
                path,
                request_id,
            }
            .into(),
            Self::Delete(path) => FileEntryDeleteRequest {
                r#type: Default::default(),
                cwd,
                path,
                request_id,
            }
            .into(),
        }
    }

    /// Reads the answer to [`Change::question`]: where the thing is now, or was.
    pub fn outcome(&self, answer: &SessionOutboundMessage) -> Result<String, NotChanged> {
        /// The payloads have the same form, but each names the path in its own way.
        macro_rules! read {
            ($request:ty, $path:ident) => {{
                let broken = || Failure::Broken(<$request>::ANSWER.into());
                let payload = &<$request>::answer(answer).ok_or_else(broken)?.payload;
                match payload.success {
                    true => payload.$path.clone().into(),
                    false => return Err(NotChanged::Refused(payload.error.clone())),
                }
            }};
        }
        let path: Option<String> = match self {
            Self::Create { .. } => read!(FileEntryCreateRequest, path),
            Self::Rename { .. } => read!(FileEntryRenameRequest, renamed_path),
            Self::Duplicate(_) => read!(FileEntryDuplicateRequest, duplicated_path),
            Self::Delete(_) => read!(FileEntryDeleteRequest, path),
        };
        // Daemons always say it.
        Ok(path.unwrap_or_default())
    }
}

pub type Found = DirectorySuggestionsResponsePayloadEntriesItem;

/// The question for the files and folders of a workspace that fit a text.
pub fn search(workspace: &str, text: &str, at_most: u32) -> DirectorySuggestionsRequest {
    DirectorySuggestionsRequest {
        r#type: Default::default(),
        query: text.to_owned(),
        cwd: Some(workspace.to_owned()),
        include_files: Some(true),
        include_directories: Some(true),
        match_mode: None,
        limit: Some(at_most.into()),
        request_id: String::new(),
    }
}

/// The question for a file of a workspace whose path ends with a text.
pub fn search_ending(workspace: &str, ending: &str) -> DirectorySuggestionsRequest {
    DirectorySuggestionsRequest {
        include_directories: Some(false),
        match_mode: Some(DirectorySuggestionsRequestMatchMode::Suffix),
        ..search(workspace, ending, 1)
    }
}

/// The answer to [`search`] and [`search_ending`].
pub fn found(answer: &DirectorySuggestionsResponsePayload) -> Result<Vec<Found>, Failure> {
    match answer.error.as_deref() {
        None | Some("") => Ok(answer.entries.clone().unwrap_or_default()),
        Some(error) => Err(refused(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &str, names: &[&str]) -> Folder {
        let entries = names.iter().map(|name| {
            serde_json::from_value(serde_json::json!({
                "name": name, "path": format!("{path}/{name}"), "kind": "file", "size": 0,
                "modifiedAt": "2026-01-01T00:00:00.000Z",
            }))
            .unwrap()
        });
        Folder {
            path: path.into(),
            entries: entries.collect(),
        }
    }

    fn open(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    #[test]
    fn an_answer_from_before_a_refresh_does_not_count() {
        for old in [Ok(folder("docs", &["OLD.md"])), Err(Failure::Closed)] {
            let mut folders = Folders::default();
            let before = folders.asked("docs");
            folders.forget_all_but(&open(&[ROOT]));
            let after = folders.asked(ROOT);
            assert_eq!(folders.answered(before, old), Listed::Outdated);
            assert_eq!((folders.get("docs"), folders.problem()), (None, None));
            assert_eq!(folders.loading(), Some(ROOT));
            let root = folder(ROOT, &["docs"]);
            folders.answered(after, Ok(root.clone()));
            assert_eq!(folders.get(ROOT).map(|root| &**root), Some(&root));
            assert_eq!(folders.loading(), None);
        }
    }

    #[test]
    fn a_refresh_keeps_what_is_open() {
        let mut folders = Folders::default();
        for path in [ROOT, "docs", "src"] {
            let round = folders.asked(path);
            folders.answered(round, Ok(folder(path, &["a"])));
        }
        folders.forget_all_but(&open(&[ROOT, "docs"]));
        let kept: Vec<_> = folders.iter().map(|folder| &*folder.path).collect();
        assert_eq!(kept, [ROOT, "docs"]);
    }

    #[test]
    fn a_problem_is_over_with_the_next_question() {
        let mut folders = Folders::default();
        let round = folders.asked("gone");
        let failed = folders.answered(round, Err(Failure::Closed));
        assert_eq!(failed, Listed::Failed(Failure::Closed));
        assert_eq!(folders.problem(), Some(&Failure::Closed));
        folders.asked(ROOT);
        assert_eq!(folders.problem(), None);
    }

    #[test]
    fn a_change_is_in_a_folder() {
        let folder = |path: &str| Change::Delete(path.into()).folder().to_owned();
        assert_eq!(
            ["a", "a/b", "a/b/c", "/a"].map(folder),
            [".", "a", "a/b", "."]
        );
    }
}
