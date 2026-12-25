//! What Paseo writes down about a worktree that it made.

use serde_json::{Value, json};

use super::branch_name;

/// The file, seen from the worktree's own Git folder.
pub const NOTE: &str = "paseo/worktree.json";

/// The note about a worktree with `branch`, which started at `base`. If nobody chose the name of the branch,
/// it can get a better one later.
pub fn note(branch: &str, base: &str, can_be_named: bool) -> Value {
    let mut note = json!({
        "version": 1,
        "baseRefName": branch_name(base),
        "baseRef": base,
        "changeRequestLookupTarget": { "headRef": branch, "localBranchName": branch },
    });
    if can_be_named {
        note["version"] = 2.into();
        note["firstAgentBranchAutoName"] =
            json!({ "status": "pending", "placeholderBranchName": branch });
    }
    note
}
