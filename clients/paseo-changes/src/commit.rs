//! What a single commit changed.
//!
//! The daemon tells with the commits which files each of them changed, and then the changes of one
//! file for each question.

use std::collections::HashMap;
use std::sync::Arc;

use paseo_content::diff::{Body, Change, File};
use paseo_protocol::{
    CheckoutCommitFileDiffResponsePayload as FileAnswer,
    CheckoutCommitsListResponsePayload as ListAnswer,
    CheckoutCommitsListResponsePayloadCommitsItemFilesItemStatus as WireStatus,
};

use crate::older::file;

/// A file of a commit, without its lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitFile {
    pub path: String,
    pub change: Change,
    pub additions: u64,
    pub deletions: u64,
}

/// Which files a commit changed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CommitFiles {
    /// The daemon is too old to tell.
    Unsupported,
    #[default]
    Loading,
    Failed,
    Known(Vec<CommitFile>),
}

impl CommitFiles {
    /// Of the commit with this name. It has none if the commit is not there any more.
    pub fn of(sha: &str, answer: &ListAnswer) -> Self {
        // Without this Paseo takes none of the answer.
        let is_incomplete = answer.commits.iter().any(|told| told.is_on_base.is_none());
        if answer.error.is_some() || is_incomplete {
            return Self::Failed;
        }
        let commit = answer.commits.iter().find(|told| told.sha == sha);
        let files = commit.into_iter().flat_map(|told| &told.files);
        let files = files.map(|told| CommitFile {
            path: told.path.clone(),
            change: match told.status {
                Some(WireStatus::Added) => Change::Added,
                Some(WireStatus::Deleted) => Change::Deleted,
                Some(WireStatus::Modified | WireStatus::Renamed) | None => Change::Modified,
            },
            additions: told.additions.0 as u64,
            deletions: told.deletions.0 as u64,
        });
        Self::Known(files.collect())
    }
}

/// What there is to see of a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitDiff {
    Unsupported,
    Loading,
    Failed,
    /// In the order of the daemon. Files that are still on their way are missing.
    Files(Vec<Arc<File>>),
}

/// What is known of the changes of one file.
#[derive(Debug, Default)]
struct Known {
    is_asked: bool,
    has_failed: bool,
    file: Option<Arc<File>>,
    /// The lines of a commit never change. That there are none may be a mistake.
    is_final: bool,
}

/// A commit that somebody looks at.
#[derive(Debug)]
pub struct OpenCommit {
    sha: String,
    list: CommitFiles,
    known: HashMap<String, Known>,
}

impl OpenCommit {
    pub fn new(sha: impl Into<String>) -> Self {
        Self {
            sha: sha.into(),
            list: CommitFiles::default(),
            known: HashMap::new(),
        }
    }

    pub fn sha(&self) -> &str {
        &self.sha
    }

    /// Files that are known stay, also if they can't be read again.
    pub fn tell_list(&mut self, list: CommitFiles) {
        let is_worse = matches!(list, CommitFiles::Loading | CommitFiles::Failed);
        if !(is_worse && matches!(self.list, CommitFiles::Known(_))) {
            self.list = list;
        }
    }

    /// The files to ask the daemon for now, each only once. Call it after every
    /// [`tell_list`](Self::tell_list) as long as the daemon can be reached.
    pub fn ask(&mut self) -> Vec<String> {
        let CommitFiles::Known(files) = &self.list else {
            return vec![];
        };
        let mut wanted = vec![];
        for file in files {
            let known = self.known.entry(file.path.clone()).or_default();
            if !known.is_asked && !known.has_failed && known.file.is_none() {
                known.is_asked = true;
                wanted.push(file.path.clone());
            }
        }
        wanted
    }

    /// Like [`ask`](Self::ask), and also for what had no lines or did not work. It is for a panel
    /// that is shown again, and for a new connection.
    pub fn ask_again(&mut self) -> Vec<String> {
        let mut wanted = vec![];
        if let CommitFiles::Known(files) = &self.list {
            for file in files {
                let known = self.known.entry(file.path.clone()).or_default();
                if !known.is_final && !known.is_asked {
                    known.is_asked = true;
                    known.has_failed = false;
                    wanted.push(file.path.clone());
                }
            }
        }
        wanted
    }

    /// The answer for one file, or None if there was none.
    pub fn tell_file(&mut self, path: &str, answer: Option<&FileAnswer>) {
        let CommitFiles::Known(files) = &self.list else {
            return;
        };
        let Some(listed) = files.iter().find(|file| file.path == path) else {
            return;
        };
        let known = self.known.entry(path.to_owned()).or_default();
        known.is_asked = false;
        let answer = answer.filter(|answer| answer.error.is_none());
        known.has_failed = answer.is_none();
        let Some(answer) = answer else {
            return;
        };
        known.is_final = answer.file.is_some();
        known.file = Some(Arc::new(match &answer.file {
            Some(wire) => file(wire),
            // Git tells nothing of the lines of a file that is no text.
            None => File {
                path: listed.path.clone(),
                old_path: None,
                change: listed.change,
                additions: listed.additions,
                deletions: listed.deletions,
                body: Body::Binary,
            },
        }));
    }

    pub fn shown(&self) -> CommitDiff {
        let files = match &self.list {
            CommitFiles::Unsupported => return CommitDiff::Unsupported,
            CommitFiles::Loading => return CommitDiff::Loading,
            CommitFiles::Failed => return CommitDiff::Failed,
            CommitFiles::Known(files) => files,
        };
        let known = || files.iter().filter_map(|file| self.known.get(&file.path));
        // As in Paseo, one file that can't be read hides all the others.
        if known().any(|known| known.has_failed) {
            return CommitDiff::Failed;
        }
        let shown: Vec<_> = known().filter_map(|known| known.file.clone()).collect();
        if shown.is_empty() && known().any(|known| known.is_asked) {
            CommitDiff::Loading
        } else {
            CommitDiff::Files(shown)
        }
    }
}
