//! Changing what a daemon keeps of a workspace: its title, its pin and whether it was seen.

use paseo_protocol::{
    WorkspaceClearAttentionRequest, WorkspaceClearAttentionRequestWorkspaceId,
    WorkspaceClearAttentionResponsePayload, WorkspaceMarkUnreadRequest,
    WorkspaceMarkUnreadResponsePayload, WorkspacePinSetRequest, WorkspacePinSetResponsePayload,
    WorkspaceRecoveryRestoreRequest, WorkspaceRecoveryRestoreResponsePayload,
    WorkspaceTitleSetRequest, WorkspaceTitleSetResponsePayload,
};

use crate::questions::Failure;

/// `None`, or a title of spaces, gives it the name back that the daemon finds for it.
pub fn rename(workspace: &str, title: Option<&str>) -> WorkspaceTitleSetRequest {
    let title = title.map(str::trim).filter(|title| !title.is_empty());
    WorkspaceTitleSetRequest {
        r#type: Default::default(),
        workspace_id: workspace.into(),
        title: title.map(Into::into),
        request_id: String::new(),
    }
}

/// The title that it has now.
pub fn renamed(answer: &WorkspaceTitleSetResponsePayload) -> Result<Option<String>, Failure> {
    agreed(answer.accepted, &answer.error, "setWorkspaceTitle rejected")?;
    Ok(answer.title.clone())
}

pub fn pin(workspace: &str, is_pinned: bool) -> WorkspacePinSetRequest {
    WorkspacePinSetRequest {
        r#type: Default::default(),
        workspace_id: workspace.into(),
        pinned: is_pinned,
        request_id: String::new(),
    }
}

pub fn pinned(answer: &WorkspacePinSetResponsePayload) -> Result<(), Failure> {
    agreed(
        answer.accepted,
        &answer.error,
        "setWorkspacePinned rejected",
    )
}

/// The user has seen what its agents did.
pub fn mark_read(workspace: &str) -> WorkspaceClearAttentionRequest {
    WorkspaceClearAttentionRequest {
        r#type: Default::default(),
        workspace_id: WorkspaceClearAttentionRequestWorkspaceId::Text(workspace.into()),
        request_id: String::new(),
    }
}

pub fn marked_read(answer: &WorkspaceClearAttentionResponsePayload) -> Result<(), Failure> {
    agreed(
        answer.success,
        &answer.error,
        "Failed to clear workspace attention",
    )
}

/// Brings it back from the archive.
pub fn restore(workspace: &str) -> WorkspaceRecoveryRestoreRequest {
    WorkspaceRecoveryRestoreRequest {
        r#type: Default::default(),
        workspace_id: workspace.into(),
        request_id: String::new(),
    }
}

pub fn restored(answer: &WorkspaceRecoveryRestoreResponsePayload) -> Result<(), Failure> {
    agreed(
        answer.accepted,
        &answer.error,
        "Workspace recovery was rejected by the host",
    )
}

/// The user wants to look at it again later.
pub fn mark_unread(workspace: &str) -> WorkspaceMarkUnreadRequest {
    WorkspaceMarkUnreadRequest {
        r#type: Default::default(),
        workspace_id: workspace.into(),
        request_id: String::new(),
    }
}

pub fn marked_unread(answer: &WorkspaceMarkUnreadResponsePayload) -> Result<(), Failure> {
    agreed(
        answer.success,
        &answer.error,
        "Failed to mark workspace unread",
    )
}

/// The user reads the reason of the daemon, if it gives one.
fn agreed(is_agreed: bool, why: &Option<String>, otherwise: &str) -> Result<(), Failure> {
    if is_agreed {
        return Ok(());
    }
    Err(Failure::Refused {
        error: why.clone().unwrap_or_else(|| otherwise.into()),
        code: None,
        request: None,
        in_answer: true,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_title_of_spaces_is_none() {
        let title = |title| rename("w", title).title;
        assert_eq!(title(Some(" new ")).as_deref(), Some("new"));
        assert_eq!(title(Some("  ")), None);
        assert_eq!(title(None), None);
    }

    #[test]
    fn a_refusal_tells_its_reason() {
        let answer = |accepted: bool, error: Option<&str>| {
            let answer = json!({
                "requestId": "r", "workspaceId": "w", "accepted": accepted, "title": "new",
                "error": error,
            });
            let answer = renamed(&serde_json::from_value(answer).unwrap());
            answer.map_err(|why| why.to_string())
        };
        assert_eq!(answer(true, None), Ok(Some("new".into())));
        assert_eq!(
            answer(false, None),
            Err("setWorkspaceTitle rejected".into())
        );
        assert_eq!(answer(false, Some("Not found")), Err("Not found".into()));
    }
}
