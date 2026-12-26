//! Branches to switch to, and what was put aside for them.
//!
//! These questions are not [`Action`](super::Action)s: nobody sees how far they are, and each one
//! is asked as often as somebody wants. After one that changed something, ask again for the folder
//! with [`Checkouts::renew`](super::Checkouts::renew).

use paseo_protocol::{
    BranchSuggestionsRequest, BranchSuggestionsRequestRefMode, BranchSuggestionsResponsePayload,
    BranchSuggestionsResponsePayloadBranchDetailsItem, CheckoutSwitchBranchRequest,
    CheckoutSwitchBranchResponsePayload, CheckoutWorktree, CheckoutWorktreesListRequest,
    CheckoutWorktreesListResponsePayload, Number, StashListRequest, StashListResponsePayload,
    StashPopRequest, StashPopResponsePayload, StashSaveRequest, StashSaveResponsePayload,
    WorkspaceBaseBranchSetRequest, WorkspaceBaseBranchSetResponsePayload,
};

use super::status::refused;
use crate::hello::ServerInfo;
use crate::questions::Failure;

/// A branch, and on which sides it is.
pub type BranchDetail = BranchSuggestionsResponsePayloadBranchDetailsItem;

/// How many branches to ask for.
const MOST: i64 = 200;

/// Whether the daemon lets a workspace have another base.
pub fn sets_base(server: &ServerInfo) -> bool {
    server.can("workspaceBaseBranch")
}

/// Something that was put aside, by its place among all that was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stash(i64);

/// Why this is still the old branch.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum NotSwitched {
    /// Something is not committed. It can be put aside first.
    #[error("{0}")]
    Uncommitted(Failure),
    #[error(transparent)]
    Failed(#[from] Failure),
}

/// The question for the branches that a folder can switch to.
pub fn list(cwd: &str) -> BranchSuggestionsRequest {
    BranchSuggestionsRequest {
        r#type: Default::default(),
        cwd: cwd.to_owned(),
        query: None,
        limit: Some(MOST),
        ref_mode: None,
        request_id: String::new(),
    }
}

/// The question for whole references that fit a text, such as `refs/heads/main`. Each can be the
/// base of a workspace.
pub fn list_bases(cwd: &str, text: &str) -> BranchSuggestionsRequest {
    BranchSuggestionsRequest {
        query: Some(text.to_owned()),
        ref_mode: Some(BranchSuggestionsRequestRefMode::Exact),
        ..list(cwd)
    }
}

/// The question for the branches that a new worktree can start from, and that fit a text.
pub fn list_details(cwd: &str, text: &str) -> BranchSuggestionsRequest {
    BranchSuggestionsRequest {
        query: Some(text.to_owned()).filter(|text| !text.is_empty()),
        limit: Some(20),
        ..list(cwd)
    }
}

/// The answer to [`list_details`]. As in Paseo, nothing is said of an error.
pub fn details(answer: &BranchSuggestionsResponsePayload) -> Vec<BranchDetail> {
    let details = answer.branch_details.iter().flatten().cloned();
    let details: Vec<_> = details.collect();
    if !details.is_empty() {
        return details;
    }
    // Older daemons only have names.
    let detail = |name: &String| BranchDetail {
        name: name.clone(),
        committer_date: Number(0.),
        has_local: None,
        has_remote: None,
        local_ahead: None,
        local_behind: None,
    };
    answer.branches.iter().map(detail).collect()
}

/// The answer to [`list`] and [`list_bases`].
pub fn listed(answer: &BranchSuggestionsResponsePayload) -> Result<Vec<String>, Failure> {
    match answer.error.as_deref() {
        None | Some("") => Ok(answer.branches.clone()),
        Some(error) => Err(said_no(error)),
    }
}

pub fn lists_worktrees(server: &ServerInfo) -> bool {
    server.can("checkoutWorktreeList")
}

/// The question for all worktrees of the repository.
pub fn list_worktrees(cwd: &str) -> CheckoutWorktreesListRequest {
    CheckoutWorktreesListRequest {
        r#type: Default::default(),
        cwd: cwd.to_owned(),
        request_id: String::new(),
    }
}

/// The answer to [`list_worktrees`].
pub fn listed_worktrees(
    answer: &CheckoutWorktreesListResponsePayload,
) -> Result<Vec<CheckoutWorktree>, Failure> {
    match &answer.error {
        None => Ok(answer.worktrees.clone()),
        Some(error) => Err(refused(error)),
    }
}

pub fn switch(cwd: &str, branch: &str) -> CheckoutSwitchBranchRequest {
    CheckoutSwitchBranchRequest {
        r#type: Default::default(),
        cwd: cwd.to_owned(),
        branch: branch.to_owned(),
        request_id: String::new(),
    }
}

/// The answer to [`switch`].
pub fn switched(answer: &CheckoutSwitchBranchResponsePayload) -> Result<(), NotSwitched> {
    let Some(error) = &answer.error else {
        return Ok(());
    };
    // The daemon has no code for this.
    let is_uncommitted = error.message.to_lowercase().contains("uncommitted");
    let failure = refused(error);
    Err(if is_uncommitted {
        NotSwitched::Uncommitted(failure)
    } else {
        NotSwitched::Failed(failure)
    })
}

/// Puts everything aside that is not committed. `branch` is where it belongs.
pub fn put_aside(cwd: &str, branch: Option<&str>) -> StashSaveRequest {
    StashSaveRequest {
        r#type: Default::default(),
        cwd: cwd.to_owned(),
        branch: branch.map(str::to_owned),
        request_id: String::new(),
    }
}

/// The answer to [`put_aside`].
pub fn was_put_aside(answer: &StashSaveResponsePayload) -> Result<(), Failure> {
    answer
        .error
        .as_ref()
        .map_or(Ok(()), |error| Err(refused(error)))
}

/// The question for all that Paseo put aside.
pub fn stashes(cwd: &str) -> StashListRequest {
    StashListRequest {
        r#type: Default::default(),
        cwd: cwd.to_owned(),
        paseo_only: Some(true),
        request_id: String::new(),
    }
}

/// What the answer to [`stashes`] has for a branch.
pub fn stash_of(answer: &StashListResponsePayload, branch: &str) -> Option<Stash> {
    let mut entries = answer.entries.iter();
    let own = entries.find(|entry| entry.branch.as_deref() == Some(branch));
    own.map(|entry| Stash(entry.index))
}

pub fn bring_back(cwd: &str, stash: Stash) -> StashPopRequest {
    StashPopRequest {
        r#type: Default::default(),
        cwd: cwd.to_owned(),
        stash_index: stash.0,
        request_id: String::new(),
    }
}

/// The answer to [`bring_back`].
pub fn was_brought_back(answer: &StashPopResponsePayload) -> Result<(), Failure> {
    answer
        .error
        .as_ref()
        .map_or(Ok(()), |error| Err(refused(error)))
}

/// `base` is one of [`list_bases`].
pub fn set_base(workspace_id: &str, base: &str) -> WorkspaceBaseBranchSetRequest {
    WorkspaceBaseBranchSetRequest {
        r#type: Default::default(),
        workspace_id: workspace_id.to_owned(),
        base_ref: base.to_owned(),
        request_id: String::new(),
    }
}

/// The answer to [`set_base`].
pub fn base_was_set(answer: &WorkspaceBaseBranchSetResponsePayload) -> Result<(), Failure> {
    if answer.accepted {
        return Ok(());
    }
    let error = answer.error.as_deref();
    Err(said_no(
        error.unwrap_or("Changing the workspace base branch failed"),
    ))
}

fn said_no(error: &str) -> Failure {
    Failure::Refused {
        error: error.to_owned(),
        code: None,
        request: None,
        in_answer: true,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn switched_with(error: Value) -> Result<(), NotSwitched> {
        let answer = json!({
            "cwd": "/a", "success": error.is_null(), "branch": "b", "error": error, "requestId": "",
        });
        switched(&serde_json::from_value(answer).unwrap())
    }

    #[test]
    fn what_is_not_committed_can_be_put_aside() {
        let error = |message: &str| json!({ "code": "UNKNOWN", "message": message });
        assert_eq!(switched_with(Value::Null), Ok(()));
        let dirty = switched_with(error("You have Uncommitted changes."));
        assert!(matches!(dirty, Err(NotSwitched::Uncommitted(_))));
        let missing = switched_with(error("Branch not found"));
        assert!(matches!(missing, Err(NotSwitched::Failed(_))));
    }

    #[test]
    fn the_latest_stash_of_a_branch_counts() {
        let entry = |index, branch: Option<&str>| json!({ "index": index, "message": "", "branch": branch, "isPaseo": true });
        let entries = [entry(0, None), entry(1, Some("b")), entry(2, Some("b"))];
        let answer = json!({ "cwd": "/a", "entries": entries, "error": null, "requestId": "" });
        let answer = serde_json::from_value(answer).unwrap();
        assert_eq!(stash_of(&answer, "b"), Some(Stash(1)));
        assert_eq!(stash_of(&answer, "main"), None);
    }
}
