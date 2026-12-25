//! Adding a project over the connection.

use paseo_client::projects::{self, NewProject, NotAdded};
use paseo_protocol::ProjectGithubCloneProtocol;
use paseo_screens::{Added, AddsProjects, Answer, Matches};
use paseo_workspaces::adding::{Protocol, Repository, Wish};

use crate::daemon::Shared;

impl AddsProjects for Shared {
    fn find_folders(&self, text: &str) -> Answer<Matches<String>> {
        let (client, text) = (self.client.clone(), text.to_owned());
        Box::pin(async move {
            let projects::Matches { found, problem } = client.find_folders(&text).await?;
            Ok(Matches { found, problem })
        })
    }

    fn find_repositories(&self, text: &str) -> Answer<Matches<Repository>> {
        let (client, text) = (self.client.clone(), text.to_owned());
        Box::pin(async move {
            let projects::Matches { found, problem } = client.find_repositories(&text).await?;
            let found = found.into_iter().map(|one| {
                Repository::found(one.id, one.name_with_owner, one.clone_url, one.description)
            });
            let found = found.collect();
            Ok(Matches { found, problem })
        })
    }

    fn add_project(&self, wish: &Wish) -> Added {
        let new = match wish.clone() {
            Wish::Open { path } => NewProject::Folder(path),
            Wish::Clone {
                address,
                protocol,
                location,
            } => NewProject::Clone {
                address,
                protocol: protocol.map(|protocol| match protocol {
                    Protocol::Https => ProjectGithubCloneProtocol::Https,
                    Protocol::Ssh => ProjectGithubCloneProtocol::Ssh,
                }),
                into: location,
            },
            Wish::Create { name, location } => NewProject::Create {
                name,
                into: location,
            },
        };
        let client = self.client.clone();
        Box::pin(async move {
            let added = client.add_project(&new).await;
            added.map(drop).map_err(|why| match why {
                NotAdded::Refused(why) => why,
                NotAdded::FolderNotFound | NotAdded::Failed(_) => Some(why.to_string()),
            })
        })
    }
}
