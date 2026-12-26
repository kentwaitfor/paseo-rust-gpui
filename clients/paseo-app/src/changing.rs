//! Changing workspaces over the connection.

use std::collections::BTreeMap;

use paseo_client::workspaces::{Archived, Removed};
use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceArchiveWarning};
use paseo_screens::{Answer, ArchivesWorkspaces, ChangesWorkspaces, RemovesProjects};

use crate::daemon::Shared;

impl ChangesWorkspaces for Shared {
    fn rename_workspace(&self, workspace: &str, title: String) -> Answer<Option<String>> {
        let (client, workspace) = (self.client.clone(), workspace.to_owned());
        Box::pin(async move { client.rename_workspace(&workspace, Some(&title)).await })
    }

    fn pin_workspace(&self, workspace: &str, is_pinned: bool) -> Answer<()> {
        let (client, workspace) = (self.client.clone(), workspace.to_owned());
        Box::pin(async move { client.pin_workspace(&workspace, is_pinned).await })
    }

    fn mark_workspace_read(&self, workspace: &str) -> Answer<()> {
        let (client, workspace) = (self.client.clone(), workspace.to_owned());
        Box::pin(async move { client.mark_workspace_read(&workspace).await })
    }

    fn mark_workspace_unread(&self, workspace: &str) -> Answer<()> {
        let (client, workspace) = (self.client.clone(), workspace.to_owned());
        Box::pin(async move { client.mark_workspace_unread(&workspace).await })
    }
}

impl ArchivesWorkspaces for Shared {
    fn inspect_archive(
        &self,
        workspaces: Vec<String>,
    ) -> Answer<BTreeMap<String, Vec<WorkspaceArchiveWarning>>> {
        let client = self.client.clone();
        Box::pin(async move { client.inspect_archive(workspaces).await })
    }

    fn archive_workspace(&self, workspace: &str, force: bool) -> Answer<Archived> {
        let (client, workspace) = (self.client.clone(), workspace.to_owned());
        Box::pin(async move { client.archive_workspace(&workspace, force).await })
    }

    fn undo_archive(&self, workspace: &str, before: Box<CreationSnapshotWorkspace>) -> Answer<()> {
        let (client, workspace) = (self.client.clone(), workspace.to_owned());
        Box::pin(async move { client.undo_archive(&workspace, before).await })
    }
}

impl RemovesProjects for Shared {
    fn remove_project(&self, project: &str, force: bool) -> Answer<Removed> {
        let (client, project) = (self.client.clone(), project.to_owned());
        Box::pin(async move { client.remove_project(&project, force).await })
    }
}
