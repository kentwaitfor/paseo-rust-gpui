//! The list of projects.

use futures_util::future::join_all;
use paseo_core::agents::Reach;
use paseo_core::workspaces::ProjectKind;
use paseo_protocol::{
    ProjectListRequestMessage, ProjectListResponseMessage, ProjectListResponseMessagePayload,
    SessionOutboundMessage, WorkspaceProjectDescriptorPayloadProjectKind,
};

use super::{Lists, Project, number};
use crate::connections::Daemon;
use crate::connections::outbox::Outbox;

impl Lists {
    /// A project as it is now, and the number of its last change.
    pub async fn project(
        &self,
        daemon: &Daemon,
        id: &str,
        outbox: &Outbox,
    ) -> (Option<Project>, i64) {
        loop {
            // Looking for its picture takes time, and others need the list meanwhile.
            let found = daemon.workspaces.project(id).await;
            let described = match &found {
                Some(project) => Some(outbox.describe(daemon, project).await),
                None => None,
            };
            let mut projects = self.projects.lock().await;
            if daemon.workspaces.project(id).await != found {
                continue;
            }
            let seq = match &described {
                Some(described) => projects.set(id, described.clone()),
                None => projects.remove(id),
            };
            return (described, number(seq));
        }
    }
}

pub async fn answer(
    daemon: &Daemon,
    request: ProjectListRequestMessage,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let lists = &daemon.lists;
    let (found, mut tracked) = loop {
        let found = daemon.workspaces.projects().await;
        let described = found.iter().map(|project| outbox.describe(daemon, project));
        let described = join_all(described).await;
        let tracked = lists.projects.lock().await;
        if daemon.workspaces.projects().await == found {
            break (described, tracked);
        }
    };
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

/// A project without the name of its picture, see [`Outbox::describe`].
pub fn project(project: &paseo_core::workspaces::Project) -> Project {
    Project {
        project_id: project.project_id.clone(),
        project_key: project.project_key.clone(),
        project_display_name: project.name().into(),
        project_custom_name: Some(project.custom_name.clone()),
        project_custom_icon_revision: Some(project.custom_icon_revision.clone()),
        project_icon_revision: None,
        project_root_path: project.root_path.clone(),
        project_kind: match project.kind {
            ProjectKind::Git => WorkspaceProjectDescriptorPayloadProjectKind::Git,
            ProjectKind::NonGit => WorkspaceProjectDescriptorPayloadProjectKind::NonGit,
        },
        sync_seq: None,
    }
}
