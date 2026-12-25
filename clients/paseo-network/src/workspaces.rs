//! Changing what the daemon keeps of a workspace. The directory tells what came of it.

use std::collections::BTreeMap;

use paseo_client::directory::Intent;
use paseo_client::workspaces::{Archived, Removed};
use paseo_client::{Failure, workspaces};
use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceArchiveWarning};

use crate::client::Client;

impl Client {
    /// Gives it another title, and says which one it has now. `None` takes the title away.
    pub async fn rename_workspace(
        &self,
        workspace: &str,
        title: Option<&str>,
    ) -> Result<Option<String>, Failure> {
        let answer = self.ask(workspaces::rename(workspace, title)).await?;
        workspaces::renamed(&answer.payload)
    }

    pub async fn pin_workspace(&self, workspace: &str, is_pinned: bool) -> Result<(), Failure> {
        let answer = self.ask(workspaces::pin(workspace, is_pinned)).await?;
        workspaces::pinned(&answer.payload)
    }

    /// The user has seen what the agents of the workspace did.
    pub async fn mark_workspace_read(&self, workspace: &str) -> Result<(), Failure> {
        let answer = self.ask(workspaces::mark_read(workspace)).await?;
        workspaces::marked_read(&answer.payload)
    }

    /// Brings it back from the archive. This can take as long as its folder does.
    pub async fn restore_workspace(&self, workspace: &str) -> Result<(), Failure> {
        let answer = self.ask(workspaces::restore(workspace)).await?;
        workspaces::restored(&answer.payload)
    }

    /// The user wants to look at it again later.
    pub async fn mark_workspace_unread(&self, workspace: &str) -> Result<(), Failure> {
        let answer = self.ask(workspaces::mark_unread(workspace)).await?;
        workspaces::marked_unread(&answer.payload)
    }

    /// What would be lost if all of these were archived together, by the workspaces.
    pub async fn inspect_archive(
        &self,
        workspaces: Vec<String>,
    ) -> Result<BTreeMap<String, Vec<WorkspaceArchiveWarning>>, Failure> {
        let answer = self.ask(workspaces::inspect_archive(workspaces)).await?;
        workspaces::inspected(&answer.payload)
    }

    /// The directory hides it at once, and has it back if it is not archived in the end.
    pub async fn archive_workspace(
        &self,
        workspace: &str,
        force: bool,
    ) -> Result<Archived, Failure> {
        let intended = self.intend(workspace, Intent::Archive);
        let answer = self.ask(workspaces::archive(workspace, force)).await;
        let archived = answer.and_then(|answer| workspaces::archived(&answer.payload));
        match &archived {
            Ok(Archived::Done { .. }) => intended.agreed(),
            Ok(Archived::Canceled | Archived::Blocked(_)) | Err(_) => intended.refused(),
        }
        archived
    }

    /// Takes back [`Self::archive_workspace`], also while that goes on. The directory has the
    /// workspace at once as it was `before`, and hides it again if the daemon can't bring it back.
    pub async fn undo_archive(
        &self,
        workspace: &str,
        before: Box<CreationSnapshotWorkspace>,
    ) -> Result<(), Failure> {
        let intended = self.intend(workspace, Intent::Undo(Some(before)));
        let answer = self.ask(workspaces::undo_archive(workspace)).await;
        let undone = answer.and_then(|answer| workspaces::undone(&answer.payload));
        match &undone {
            Ok(()) => intended.agreed(),
            Err(_) => intended.refused(),
        }
        undone
    }

    /// Archives the workspaces of a project and forgets it.
    pub async fn remove_project(&self, project: &str, force: bool) -> Result<Removed, Failure> {
        let answer = self.ask(workspaces::remove_project(project, force)).await?;
        workspaces::removed(&answer.payload)
    }
}
