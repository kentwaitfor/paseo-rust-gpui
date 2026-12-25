//! Changing what the daemon keeps of a workspace. The directory tells what came of it.

use paseo_client::{Failure, workspaces};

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
}
