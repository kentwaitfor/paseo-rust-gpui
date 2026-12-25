//! The pictures of projects that a client heard of.

use std::sync::{Arc, PoisonError};

use paseo_core::workspaces::Project;
use paseo_protocol::WorkspaceProjectDescriptorPayload;

use super::Outbox;
use crate::connections::{Daemon, lists};
use crate::icons::Shown;

/// A picture, and whether the client was the owner then.
pub struct Told {
    owner: bool,
    shown: Arc<Shown>,
}

impl Outbox {
    /// The picture of a project now. The client gets this one if it asks for the picture next.
    async fn new_icon(&self, daemon: &Daemon, project: &Project) -> Arc<Shown> {
        loop {
            let owner = self.session.rights().reach_daemon_files();
            let shown = daemon.icons.of(project, owner).await;
            // The rights can change while it looks.
            if self.session.rights().reach_daemon_files() == owner {
                let told = Told {
                    owner,
                    shown: Arc::clone(&shown),
                };
                let mut icons = self.icons.lock().unwrap_or_else(PoisonError::into_inner);
                icons.insert(project.project_id.clone(), told);
                return shown;
            }
        }
    }

    /// The picture that belongs to the last revision that the client heard of.
    pub async fn icon(&self, daemon: &Daemon, project: &Project) -> Arc<Shown> {
        let owner = self.session.rights().reach_daemon_files();
        let told = {
            let icons = self.icons.lock().unwrap_or_else(PoisonError::into_inner);
            let told = icons.get(&project.project_id);
            told.filter(|told| told.owner == owner)
                .map(|told| Arc::clone(&told.shown))
        };
        match told {
            Some(shown) => shown,
            None => self.new_icon(daemon, project).await,
        }
    }

    /// A project with the name of its picture.
    pub async fn describe(
        &self,
        daemon: &Daemon,
        project: &Project,
    ) -> WorkspaceProjectDescriptorPayload {
        let icon = self.new_icon(daemon, project).await;
        let mut described = lists::project(project);
        described.project_icon_revision = Some(icon.revision.clone());
        described
    }
}
