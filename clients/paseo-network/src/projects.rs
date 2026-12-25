//! Adding a project.

use paseo_client::Failure;
use paseo_client::projects::{self, Matches, NewProject, NotAdded};
use paseo_protocol::{GithubRepository, WorkspaceProjectDescriptorPayload};

use crate::client::Client;

impl Client {
    /// Adds a project, and shows it. The daemon has no name for the request, so it must not get it
    /// again after a lost connection.
    pub async fn add_project(
        &self,
        new: &NewProject,
    ) -> Result<WorkspaceProjectDescriptorPayload, NotAdded> {
        let answer = self.ask_any(new.question()).await?;
        let project = new.outcome(&answer)?;
        self.accept_project(project.clone());
        Ok(project)
    }

    /// Finds folders on the daemon's machine.
    pub async fn find_folders(&self, text: &str) -> Result<Matches<String>, Failure> {
        let answer = self.ask(projects::find_folders(text)).await?;
        Ok(projects::found_folders(&answer.payload))
    }

    pub async fn find_repositories(
        &self,
        text: &str,
    ) -> Result<Matches<GithubRepository>, Failure> {
        let answer = self.ask(projects::find_repositories(text)).await?;
        Ok(projects::found_repositories(&answer.payload))
    }
}
