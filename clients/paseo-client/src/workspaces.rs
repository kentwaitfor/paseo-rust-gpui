//! Changing what a daemon keeps of a workspace: its title, its pin and whether it was seen. And
//! archiving it.

use std::collections::BTreeMap;

use paseo_protocol::{
    ArchiveWorkspaceRequest, ArchiveWorkspaceResponseMessagePayload, ProjectRemoveRequest,
    ProjectRemoveResponsePayload, WorkspaceArchiveInspectRequest,
    WorkspaceArchiveInspectResponsePayload, WorkspaceArchiveUndoRequest,
    WorkspaceArchiveUndoResponsePayload, WorkspaceArchiveWarning, WorkspaceClearAttentionRequest,
    WorkspaceClearAttentionRequestWorkspaceId, WorkspaceClearAttentionResponsePayload,
    WorkspaceMarkUnreadRequest, WorkspaceMarkUnreadResponsePayload, WorkspacePinSetRequest,
    WorkspacePinSetResponsePayload, WorkspaceRecoveryRestoreRequest,
    WorkspaceRecoveryRestoreResponsePayload, WorkspaceTitleSetRequest,
    WorkspaceTitleSetResponsePayload,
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

/// What came of archiving a workspace, if the daemon did not fail.
#[derive(Debug, Clone, PartialEq)]
pub enum Archived {
    Done {
        /// The folder that should be gone and is still there.
        left_behind: Option<String>,
    },
    /// Somebody took it back before it was done.
    Canceled,
    /// Something would be lost that nobody agreed to. Nothing has changed.
    Blocked(Vec<WorkspaceArchiveWarning>),
}

/// Asks what would be lost if all of these were archived together.
pub fn inspect_archive(
    workspaces: impl IntoIterator<Item = String>,
) -> WorkspaceArchiveInspectRequest {
    WorkspaceArchiveInspectRequest {
        r#type: Default::default(),
        workspace_ids: workspaces.into_iter().collect(),
        request_id: String::new(),
    }
}

/// By the workspaces.
pub fn inspected(
    answer: &WorkspaceArchiveInspectResponsePayload,
) -> Result<BTreeMap<String, Vec<WorkspaceArchiveWarning>>, Failure> {
    let errors = answer.results.iter().map(|result| &result.error);
    let mut errors = std::iter::once(&answer.error).chain(errors).flatten();
    if let Some(why) = errors.find(|why| !why.is_empty()) {
        return Err(refused(why));
    }
    let results = answer.results.iter();
    let results = results.map(|own| (own.workspace_id.clone(), own.warnings.clone()));
    Ok(results.collect())
}

/// If `force`, whatever is lost with it.
pub fn archive(workspace: &str, force: bool) -> ArchiveWorkspaceRequest {
    ArchiveWorkspaceRequest {
        r#type: Default::default(),
        workspace_id: workspace.into(),
        force: force.then_some(true),
        request_id: String::new(),
    }
}

pub fn archived(answer: &ArchiveWorkspaceResponseMessagePayload) -> Result<Archived, Failure> {
    if answer.canceled == Some(true) {
        return Ok(Archived::Canceled);
    }
    if let Some(warnings) = answer.warnings.as_ref().filter(|all| !all.is_empty()) {
        return Ok(Archived::Blocked(warnings.clone()));
    }
    match answer.error.as_ref().filter(|why| !why.is_empty()) {
        Some(why) => Err(refused(why)),
        None => Ok(Archived::Done {
            left_behind: answer
                .directory_left_behind
                .as_ref()
                .map(|left| left.path.clone()),
        }),
    }
}

/// Also while the archive still goes on.
pub fn undo_archive(workspace: &str) -> WorkspaceArchiveUndoRequest {
    WorkspaceArchiveUndoRequest {
        r#type: Default::default(),
        workspace_id: workspace.into(),
        request_id: String::new(),
    }
}

pub fn undone(answer: &WorkspaceArchiveUndoResponsePayload) -> Result<(), Failure> {
    let otherwise = "The host could not undo the workspace archive";
    agreed(answer.accepted, &answer.error, otherwise)
}

/// What came of removing a project, if the daemon did not fail.
#[derive(Debug, Clone, PartialEq)]
pub enum Removed {
    Done,
    /// Something would be lost that nobody agreed to, by the workspaces.
    Blocked(Vec<(String, Vec<WorkspaceArchiveWarning>)>),
}

/// With all its workspaces. If `force`, whatever is lost with them.
pub fn remove_project(project: &str, force: bool) -> ProjectRemoveRequest {
    ProjectRemoveRequest {
        r#type: Default::default(),
        project_id: project.into(),
        force: force.then_some(true),
        request_id: String::new(),
    }
}

pub fn removed(answer: &ProjectRemoveResponsePayload) -> Result<Removed, Failure> {
    let blocked = answer.blocked.iter().flatten();
    let blocked = blocked.map(|own| (own.workspace_id.clone(), own.warnings.clone()));
    let blocked: Vec<_> = blocked.collect();
    if !answer.accepted && !blocked.is_empty() {
        return Ok(Removed::Blocked(blocked));
    }
    agreed(answer.accepted, &answer.error, "removeProject rejected")?;
    Ok(Removed::Done)
}

/// The user reads the reason of the daemon, if it gives one.
fn agreed(is_agreed: bool, why: &Option<String>, otherwise: &str) -> Result<(), Failure> {
    if is_agreed {
        return Ok(());
    }
    Err(refused(why.as_deref().unwrap_or(otherwise)))
}

fn refused(why: &str) -> Failure {
    Failure::Refused {
        error: why.into(),
        code: None,
        request: None,
        in_answer: true,
    }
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

    #[test]
    fn a_blocked_archive_is_no_failure() {
        let answer = |more: serde_json::Value| {
            let mut answer = json!({
                "requestId": "r", "workspaceId": "w", "archivedAt": null, "error": null,
            });
            let more = more.as_object().unwrap().clone();
            answer.as_object_mut().unwrap().extend(more);
            archived(&serde_json::from_value(answer).unwrap()).map_err(|why| why.to_string())
        };
        let left_behind = Some("/a".to_owned());
        assert_eq!(
            answer(json!({ "directoryLeftBehind": { "path": "/a", "reason": "busy" } })),
            Ok(Archived::Done { left_behind })
        );
        let blocked = answer(json!({ "error": "no", "warnings": [{ "message": "one" }] }));
        assert!(matches!(blocked, Ok(Archived::Blocked(all)) if all[0].message == "one"));
        assert_eq!(
            answer(json!({ "error": "no", "warnings": [] })),
            Err("no".into())
        );
        assert_eq!(
            answer(json!({ "canceled": true, "error": "no" })),
            Ok(Archived::Canceled)
        );
    }

    #[test]
    fn a_project_that_is_blocked_tells_by_what() {
        let answer = |accepted: bool, blocked: serde_json::Value| {
            let answer = json!({
                "requestId": "r", "projectId": "p", "accepted": accepted, "error": null,
                "blocked": blocked,
            });
            removed(&serde_json::from_value(answer).unwrap()).map_err(|why| why.to_string())
        };
        let blocked = json!([{ "workspaceId": "w", "warnings": [{ "message": "one" }] }]);
        assert_eq!(answer(true, json!([])), Ok(Removed::Done));
        assert!(matches!(answer(false, blocked), Ok(Removed::Blocked(all)) if all[0].0 == "w"));
        assert_eq!(
            answer(false, json!([])),
            Err("removeProject rejected".into())
        );
    }

    #[test]
    fn one_that_was_not_inspected_fails_all() {
        let answer = |error: Option<&str>| {
            let answer = json!({ "requestId": "r", "error": null, "results": [
                { "workspaceId": "a", "warnings": [{ "message": "one" }], "error": null },
                { "workspaceId": "b", "warnings": [], "error": error },
            ] });
            inspected(&serde_json::from_value(answer).unwrap()).map_err(|why| why.to_string())
        };
        assert_eq!(answer(None).unwrap()["a"].len(), 1);
        assert_eq!(answer(Some("gone")), Err("gone".into()));
    }
}
