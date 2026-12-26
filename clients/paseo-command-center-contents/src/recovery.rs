//! What a host says of one workspace that it does not list any more.

use paseo_archive::{Restorable, Verdict};
use paseo_protocol::{
    WorkspaceArchiveListRequest, WorkspaceArchiveListResponse, WorkspaceRecoveryInspectRequest,
    WorkspaceRecoveryInspectResponse, WorkspaceRecoveryState as Said,
};

use crate::wire::time;

/// Asks whether it is in the archive.
pub fn look_up(workspace: &str) -> WorkspaceArchiveListRequest {
    WorkspaceArchiveListRequest {
        r#type: Default::default(),
        request_id: String::new(),
        limit: 1,
        query: None,
        workspace_id: Some(workspace.into()),
        include_background: Some(true),
        before: None,
    }
}

/// Since when it is in the archive, in milliseconds since 1970.
pub fn found(answer: &WorkspaceArchiveListResponse, workspace: &str) -> Option<i64> {
    let mut all = answer.payload.workspaces.iter();
    let own = all.find(|own| own.workspace_id == workspace)?;
    Some(time(&own.archived_at))
}

/// Asks whether it can come back.
pub fn inspect(workspace: &str) -> WorkspaceRecoveryInspectRequest {
    WorkspaceRecoveryInspectRequest {
        r#type: Default::default(),
        workspace_id: workspace.into(),
        request_id: String::new(),
    }
}

pub fn verdict(answer: &WorkspaceRecoveryInspectResponse) -> Verdict {
    match &answer.payload.state {
        Said::Recoverable(own) => {
            let branch = match &*own.action {
                // The branch is news only then.
                "restore" => own.branch.clone(),
                "unarchive" | "recreate_directory" => None,
                _ => return Verdict::Unknown,
            };
            Verdict::Restorable(Restorable {
                name: own.workspace_name.clone(),
                branch,
            })
        }
        Said::Unavailable(own) => Verdict::Impossible(own.message.clone()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn told(state: &serde_json::Value) -> Verdict {
        let answer = json!({
            "type": "workspace.recovery.inspect.response",
            "payload": { "requestId": "", "state": state },
        });
        verdict(&serde_json::from_value(answer).expect("an answer"))
    }

    #[test]
    fn the_branch_counts_only_for_a_new_worktree() {
        let of = |action: &str| {
            told(&json!({
                "kind": "recoverable", "workspaceId": "w", "workspaceName": "old",
                "action": action, "branch": "topic",
            }))
        };
        let restorable = |branch: Option<&str>| {
            Verdict::Restorable(Restorable {
                name: "old".into(),
                branch: branch.map(Into::into),
            })
        };
        assert_eq!(of("restore"), restorable(Some("topic")));
        assert_eq!(of("unarchive"), restorable(None));
        assert_eq!(of("recreate_directory"), restorable(None));
        assert_eq!(of("something new"), Verdict::Unknown);
        let gone = json!({
            "kind": "unavailable", "workspaceId": "w", "reason": "x", "message": "No folder",
        });
        assert_eq!(told(&gone), Verdict::Impossible("No folder".into()));
    }
}
