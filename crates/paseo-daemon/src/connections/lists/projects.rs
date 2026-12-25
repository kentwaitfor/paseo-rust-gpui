//! The list of projects.

use paseo_core::agents::Reach;
use paseo_core::workspaces::ProjectKind;
use paseo_protocol::{
    ProjectListRequestMessage, ProjectListResponseMessage, ProjectListResponseMessagePayload,
    SessionOutboundMessage, WorkspaceProjectDescriptorPayloadProjectKind,
};

use super::{Lists, Project, number};
use crate::connections::Daemon;

impl Lists {
    /// A project as it is now, and the number of its last change.
    pub async fn project(&self, daemon: &Daemon, id: &str) -> (Option<Project>, i64) {
        let mut projects = self.projects.lock().await;
        let Some(found) = daemon.workspaces.project(id).await else {
            return (None, number(projects.remove(id)));
        };
        let described = project(&found);
        let seq = projects.set(id, described.clone());
        (Some(described), number(seq))
    }
}

pub async fn answer(daemon: &Daemon, request: ProjectListRequestMessage) -> SessionOutboundMessage {
    let lists = &daemon.lists;
    let mut tracked = lists.projects.lock().await;
    let found = daemon.workspaces.projects().await;
    let found: Vec<_> = found.iter().map(project).collect();
    let (projects, sync) = match request.sync {
        None => (found, None),
        Some(sync) => {
            tracked.set_all(
                found
                    .into_iter()
                    .map(|project| (project.project_id.clone(), project)),
            );
            let update = tracked.read(lists.after(&sync, Reach::Nothing));
            let meta = lists.meta(&update, Reach::Nothing);
            let projects = update.entries.into_iter().map(|(seq, mut project)| {
                project.sync_seq = Some(number(seq));
                project
            });
            (projects.collect(), Some(meta))
        }
    };
    SessionOutboundMessage::ProjectListResponse(Box::new(ProjectListResponseMessage {
        r#type: Default::default(),
        payload: ProjectListResponseMessagePayload {
            request_id: request.request_id,
            projects,
            sync,
        },
    }))
}

/// A project in a list.
pub fn project(project: &paseo_core::workspaces::Project) -> Project {
    Project {
        project_id: project.project_id.clone(),
        project_key: project.project_key.clone(),
        project_display_name: project.name().into(),
        project_custom_name: Some(project.custom_name.clone()),
        project_custom_icon_revision: Some(project.custom_icon_revision.clone()),
        // Looking for a picture in the project's files comes later.
        project_icon_revision: None,
        project_root_path: project.root_path.clone(),
        project_kind: match project.kind {
            ProjectKind::Git => WorkspaceProjectDescriptorPayloadProjectKind::Git,
            ProjectKind::NonGit => WorkspaceProjectDescriptorPayloadProjectKind::NonGit,
        },
        sync_seq: None,
    }
}
