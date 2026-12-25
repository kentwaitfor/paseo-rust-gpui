//! Changing workspaces over the connection.

use paseo_screens::{Answer, ChangesWorkspaces};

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
