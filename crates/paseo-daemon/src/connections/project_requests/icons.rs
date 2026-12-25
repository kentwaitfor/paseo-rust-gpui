//! Answers to requests about the pictures of projects.

use std::path::PathBuf;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use paseo_protocol::{
    ProjectIconGetRequest, ProjectIconGetResponse, ProjectIconGetResponsePayload,
    ProjectIconRequest, ProjectIconResponse, ProjectIconResponsePayload,
    ProjectIconResponsePayloadIcon as Icon, ProjectIconSetRequest, ProjectIconSetResponse,
    ProjectIconSetResponsePayload, ProjectIconSource, SessionOutboundMessage as Answer,
};

use crate::adapters::folder::is_secret;
use crate::connections::Daemon;
use crate::connections::outbox::Outbox;

pub async fn choose_icon(daemon: &Daemon, request: ProjectIconSetRequest) -> Answer {
    let data = match &request.source {
        ProjectIconSource::Automatic(_) => None,
        ProjectIconSource::Upload(upload) => Some(&*upload.data),
    };
    let chosen = daemon
        .icons
        .choose(&daemon.workspaces, &request.project_id, data);
    let error = chosen.await.err().map(|error| error.to_string());
    Answer::ProjectIconSetResponse(Box::new(ProjectIconSetResponse {
        r#type: Default::default(),
        payload: ProjectIconSetResponsePayload {
            request_id: request.request_id,
            project_id: request.project_id,
            accepted: error.is_none(),
            error,
        },
    }))
}

pub async fn icon(daemon: &Daemon, request: ProjectIconGetRequest, outbox: &Outbox) -> Answer {
    let project = daemon.workspaces.project_or_archived(&request.project_id);
    let (icon, error) = match project.await {
        None => (None, Some("Project not found".into())),
        Some(project) => {
            let shown = outbox.icon(daemon, &project).await;
            let icon = shown.picture.as_ref().map(|picture| Icon {
                data: picture.data.clone(),
                mime_type: picture.mime.into(),
            });
            (icon, None)
        }
    };
    Answer::ProjectIconGetResponse(Box::new(ProjectIconGetResponse {
        r#type: Default::default(),
        payload: ProjectIconGetResponsePayload {
            project_id: request.project_id,
            icon,
            error,
            request_id: request.request_id,
        },
    }))
}

/// The picture in any folder, for older clients.
pub async fn icon_in(daemon: &Daemon, request: ProjectIconRequest, outbox: &Outbox) -> Answer {
    let folder = request.cwd.trim();
    let owner = outbox.session.rights().reach_daemon_files();
    let hidden = |folder: &str| {
        let folder = PathBuf::from(daemon.workspaces.absolute(folder));
        is_secret(daemon.workspaces.home(), &folder, owner)
    };
    let (cwd, icon, error) = match folder {
        "" => (request.cwd.clone(), None, Some("cwd is required")),
        folder if hidden(folder) => {
            let error = "Access to Paseo daemon state is not allowed";
            (folder.to_owned(), None, Some(error))
        }
        // A `~` is not read here, as in Paseo.
        folder => {
            let icon = daemon.icons.find(folder.into(), owner).await;
            (folder.to_owned(), icon, None)
        }
    };
    Answer::ProjectIconResponse(Box::new(ProjectIconResponse {
        r#type: Default::default(),
        payload: ProjectIconResponsePayload {
            cwd,
            icon: icon.map(|icon| Icon {
                data: BASE64_STANDARD.encode(icon.bytes),
                mime_type: icon.mime.into(),
            }),
            error: error.map(str::to_owned),
            request_id: request.request_id,
        },
    }))
}
