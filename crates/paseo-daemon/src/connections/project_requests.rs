//! Answers to requests that add, make, rename and suggest projects.

use paseo_core::workspaces::Project;
use paseo_protocol::{
    ProjectAddRequest, ProjectAddResponse, ProjectAddResponsePayload,
    ProjectAddResponsePayloadErrorCode, ProjectCreateDirectoryRequest,
    ProjectCreateDirectoryResponse, ProjectCreateDirectoryResponsePayload, ProjectRenameRequest,
    ProjectRenameResponse, ProjectRenameResponsePayload, SessionOutboundMessage as Answer,
};

use super::Daemon;
use super::outbox::Outbox;
use crate::agents::now;
use crate::workspaces::OpenError;

mod cloning;
mod icons;
mod suggestions;

pub use cloning::{clone, search};
pub use icons::{choose_icon, icon, icon_in};
pub use suggestions::{SuggestError, suggest};

pub async fn add(daemon: &Daemon, request: ProjectAddRequest, outbox: &Outbox) -> Answer {
    let added = daemon.workspaces.add_project(&request.cwd).await;
    let (project, error, error_code) = match added {
        Ok(project) => (Some(outbox.describe(daemon, &project).await), None, None),
        Err(error) => {
            tracing::error!(%error, "a project was not added");
            let missing = matches!(error, OpenError::NotFound(_));
            let code = ProjectAddResponsePayloadErrorCode::DirectoryNotFound;
            (None, Some(error.to_string()), missing.then_some(Some(code)))
        }
    };
    Answer::ProjectAddResponse(Box::new(ProjectAddResponse {
        r#type: Default::default(),
        payload: ProjectAddResponsePayload {
            request_id: request.request_id,
            project,
            error,
            error_code,
        },
    }))
}

pub async fn make(
    daemon: &Daemon,
    request: ProjectCreateDirectoryRequest,
    outbox: &Outbox,
) -> Answer {
    let workspaces = &daemon.workspaces;
    let made = workspaces.make_project(&request.parent_path, &request.name);
    let payload = match made.await {
        Ok(project) => ProjectCreateDirectoryResponsePayload {
            request_id: request.request_id,
            directory_path: Some(project.root_path.clone()),
            project: Some(outbox.describe(daemon, &project).await),
            error: None,
            error_code: None,
        },
        Err(error) => {
            tracing::error!(%error, "a project's folder was not made");
            ProjectCreateDirectoryResponsePayload {
                request_id: request.request_id,
                project: None,
                error: Some(error.to_string()),
                error_code: Some(error.code().into()),
                directory_path: error.path(),
            }
        }
    };
    Answer::ProjectCreateDirectoryResponse(Box::new(ProjectCreateDirectoryResponse {
        r#type: Default::default(),
        payload,
    }))
}

pub async fn rename(daemon: &Daemon, request: ProjectRenameRequest, outbox: &Outbox) -> Answer {
    let name = request.custom_name.as_deref().map(str::trim);
    let name = name.filter(|name| !name.is_empty()).map(str::to_owned);
    let id = request.project_id;
    let at = now();
    let set = |project: &mut Project| project.custom_name.clone_from(&name);
    let renamed = daemon.workspaces.change_project(&id, &at, set);
    let error = match renamed.await {
        Ok(true) => None,
        Ok(false) => Some("Project not found".into()),
        Err(error) => {
            tracing::error!(%error, project = id, "a project was not renamed");
            outbox
                .log(&format!("Failed to rename project: {error}"))
                .await;
            Some(error.to_string())
        }
    };
    Answer::ProjectRenameResponse(Box::new(ProjectRenameResponse {
        r#type: Default::default(),
        payload: ProjectRenameResponsePayload {
            request_id: request.request_id,
            project_id: id,
            accepted: error.is_none(),
            custom_name: name.filter(|_| error.is_none()),
            error,
        },
    }))
}
