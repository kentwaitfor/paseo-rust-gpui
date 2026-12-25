//! What Paseo writes down about a worktree that it made.

use serde_json::{Value, json};

use super::branch_name;

/// The file, seen from the worktree's own Git folder.
pub const NOTE: &str = "paseo/worktree.json";

/// The note about a worktree with `branch`, which started at `base`. If nobody chose the name of the branch,
/// it can get a better one later.
pub fn note(branch: &str, base: &str, can_be_named: bool) -> Value {
    let mut note = note_again(Some(branch), base, Some(base));
    if can_be_named {
        note["version"] = 2.into();
        note["firstAgentBranchAutoName"] =
            json!({ "status": "pending", "placeholderBranchName": branch });
    }
    note
}

/// The note about a worktree that was made again, with `branch` or with a commit. `known` is the full name of
/// its base if that is still there.
pub fn note_again(branch: Option<&str>, base: &str, known: Option<&str>) -> Value {
    let mut note = json!({ "version": 1, "baseRefName": branch_name(base) });
    if let Some(known) = known {
        note["baseRef"] = known.into();
    }
    if let Some(branch) = branch {
        note["changeRequestLookupTarget"] = json!({ "headRef": branch, "localBranchName": branch });
    }
    note
}
