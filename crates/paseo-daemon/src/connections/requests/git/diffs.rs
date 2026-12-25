//! The changed lines of a commit and of a checkout.

use std::path::Path;

use paseo_core::git::{Change, Entry, Hunk, LineKind, Span};
use paseo_protocol::{
    CheckoutCommitFileDiffRequest, CheckoutCommitFileDiffResponse,
    CheckoutCommitFileDiffResponsePayload, CheckoutDiffGetRequest, CheckoutDiffGetRequestCompare,
    CheckoutDiffGetRequestCompareMode as Mode, CheckoutDiffGetResponse,
    CheckoutDiffGetResponsePayload, CheckoutDiffGetResponsePayloadError,
    CheckoutDiffGetResponsePayloadErrorCode as Code,
    CheckoutDiffGetResponsePayloadFilesItem as File,
    CheckoutDiffGetResponsePayloadFilesItemHunksItem as HunkItem,
    CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItem as LineItem,
    CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItemTokensItem as TokenItem,
    CheckoutDiffGetResponsePayloadFilesItemHunksItemLinesItemType as LineType,
    CheckoutDiffGetResponsePayloadFilesItemStatus as Status, Number,
};

use super::unknown;
use crate::adapters::git::diffs::{
    Body, Comparison, From, LARGEST_DIFF, LARGEST_FILE, MOST_FILES, Runs, Sides, To, Unread, base,
    of_commit as changed_by, root,
};
use crate::connections::Daemon;

/// How long all files may be in a message, in bytes. More does not fit through Paseo's relay.
const LONGEST: usize = 24_108_008;
pub(super) const TOO_LARGE: &str = "Diff too large to display";

pub async fn of_commit(
    daemon: &Daemon,
    request: CheckoutCommitFileDiffRequest,
) -> CheckoutCommitFileDiffResponse {
    let found = match refused(&request.sha, &request.path) {
        Some(reason) => Err(unknown(&reason)),
        None => {
            let folder = daemon.workspaces.absolute(&request.cwd);
            let found = changed_by(&folder, &request.sha, &request.path).await;
            found.map_err(|error| unknown(&error))
        }
    };
    let (found, error) = match found {
        Ok(found) => (found, None),
        Err(error) => (None, Some(error)),
    };
    CheckoutCommitFileDiffResponse {
        r#type: Default::default(),
        payload: CheckoutCommitFileDiffResponsePayload {
            cwd: request.cwd,
            sha: request.sha,
            path: request.path,
            file: found.map(|(entry, body)| describe(&entry, body)),
            error,
            request_id: request.request_id,
        },
    }
}

/// Why a client may not ask for this.
fn refused(commit: &str, path: &str) -> Option<String> {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._/-".contains(&byte);
    if commit.is_empty() || !commit.bytes().all(is_plain) || commit.contains("..") {
        return Some(format!("Invalid commit: {commit}"));
    }
    let mut parts = path.split(['/', '\\']);
    let is_outside = Path::new(path).is_absolute() || parts.any(|part| part == "..");
    (path.is_empty() || is_outside).then(|| format!("Invalid path: {path}"))
}

pub async fn of_checkout(
    daemon: &Daemon,
    request: CheckoutDiffGetRequest,
) -> CheckoutDiffGetResponse {
    let folder = daemon.workspaces.absolute(&request.cwd);
    let mut payload = CheckoutDiffGetResponsePayload {
        cwd: folder.clone(),
        files: Vec::new(),
        error: None,
        diff_too_large: None,
        request_id: request.request_id,
    };
    match changes(&folder, &request.compare, daemon.workspaces.all_worktrees()).await {
        Ok(files) if fits(&files) => payload.files = files,
        Ok(_) => {
            payload.error = Some(unknown(&TOO_LARGE));
            payload.diff_too_large = Some(true);
        }
        Err(failed) => {
            payload.error = Some(failed.error);
            payload.diff_too_large = failed.is_late.then_some(false);
        }
    }
    CheckoutDiffGetResponse {
        r#type: Default::default(),
        payload,
    }
}

/// Whether the files fit into a message.
pub(super) fn fits(files: &[File]) -> bool {
    let sizes = files.iter();
    let sizes = sizes.map(|file| serde_json::to_vec(file).map_or(0, |json| json.len()));
    // There are brackets around the files, and a comma between two.
    sizes.sum::<usize>() + files.len().max(1) < LONGEST
}

struct Failed {
    error: CheckoutDiffGetResponsePayloadError,
    /// The comparison had begun. Paseo then also says that its size was not the reason.
    is_late: bool,
}

/// Why there is nothing to compare.
pub(super) fn not_begun(error: &Unread) -> CheckoutDiffGetResponsePayloadError {
    let mut described = unknown(error);
    if matches!(error, Unread::NoRepository(_)) {
        described.code = Code::NOTGITREPO;
    }
    described
}

async fn changes(
    folder: &str,
    compare: &CheckoutDiffGetRequestCompare,
    all: &Path,
) -> Result<Vec<File>, Failed> {
    let early = |error: Unread| Failed {
        error: not_begun(&error),
        is_late: false,
    };
    let from = match compare.mode {
        Mode::Uncommitted => From::Commit("HEAD".into()),
        Mode::Base | Mode::All => match base(folder, compare.base_ref.as_deref(), all).await {
            Ok(Some(base)) => From::Split(base),
            Ok(None) => return Ok(Vec::new()),
            Err(error) => return Err(early(error)),
        },
    };
    let sides = Sides {
        from,
        to: match compare.mode {
            Mode::Base => To::Commit("HEAD".into()),
            Mode::Uncommitted | Mode::All => To::Folder,
        },
        are_spaces_ignored: compare.ignore_whitespace == Some(true),
    };
    let root = root(folder).await.map_err(early)?;
    files(&root, &sides).await.map_err(|error| Failed {
        error: unknown(&error),
        is_late: true,
    })
}

async fn files(root: &str, sides: &Sides) -> Result<Vec<File>, Unread> {
    let mut comparison = Comparison::new(root, sides).await?;
    let entries: Vec<Entry> = comparison.entries().cloned().collect();
    let is_too_long = entries.len() > MOST_FILES;
    let mut left = LARGEST_DIFF;
    let mut files = Vec::with_capacity(entries.len());
    for (place, entry) in entries.iter().enumerate() {
        let body = match entry.is_text && !is_too_long {
            true => comparison.body(place, LARGEST_FILE, left).await?,
            false => None,
        };
        left -= body.as_ref().map_or(0, |body| body.size);
        files.push(describe(entry, body));
    }
    Ok(files)
}

pub(super) fn describe(entry: &Entry, body: Option<Body>) -> File {
    let number = |count: u32| f64::from(count).into();
    File {
        path: entry.path.clone(),
        old_path: entry.old_path.clone(),
        is_new: entry.change == Change::Added,
        is_deleted: entry.change == Change::Deleted,
        additions: number(entry.added),
        deletions: number(entry.deleted),
        status: Some(match &body {
            _ if !entry.is_text => Status::Binary,
            Some(_) => Status::Ok,
            None => Status::TooLarge,
        }),
        hunks: body.map_or_else(Vec::new, |body| {
            let hunks = body.hunks.into_iter();
            hunks
                .map(|(hunk, runs)| describe_hunk(hunk, runs))
                .collect()
        }),
    }
}

fn describe_hunk(hunk: Hunk, runs: Runs) -> HunkItem {
    let numbers = |span: Span| -> (Number, Number) {
        (f64::from(span.start).into(), f64::from(span.count).into())
    };
    let ((old_start, old_count), (new_start, new_count)) = (numbers(hunk.old), numbers(hunk.new));
    let lines = hunk.lines.into_iter().zip(runs);
    let lines = lines.map(|(line, runs)| LineItem {
        r#type: match line.kind {
            LineKind::Header => LineType::Header,
            LineKind::Unchanged => LineType::Context,
            LineKind::Added => LineType::Add,
            LineKind::Removed => LineType::Remove,
        },
        tokens: runs.map(|runs| {
            let mut rest = line.text.as_str();
            let tokens = runs.into_iter().map(|run| {
                let (text, others) = rest.split_at(run.length);
                rest = others;
                TokenItem {
                    text: text.to_owned(),
                    style: run.styles.map(|styles| styles.to_string()),
                }
            });
            tokens.collect()
        }),
        content: line.text,
    });
    HunkItem {
        old_start,
        old_count,
        new_start,
        new_count,
        lines: lines.collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_reach_git() {
        for commit in ["", "a..b", "HEAD~1", "a b", "@{1}", "a:b"] {
            let reason = Some(format!("Invalid commit: {commit}"));
            assert_eq!(refused(commit, "a"), reason);
        }
        for path in ["", "/etc", "a/../b", "a\\..\\b"] {
            let reason = Some(format!("Invalid path: {path}"));
            assert_eq!(refused("12ab", path), reason);
        }
        assert_eq!(refused("feature/a-1", "a..b/c d"), None);
    }
}
