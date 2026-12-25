//! What a pull request says about its branch.

use paseo_core::git::{Fork, Offered, OfferedAt, Source};
use paseo_core::remotes::{Address, HostKind};
use serde::Deserialize;

use super::reading::RepositoryView;
use super::{Failure, GitHub, Place};
use crate::adapters::host_program::lenient;

/// Paseo's question.
const QUESTION: &str = "
query PullRequestCheckoutTarget($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      number
      baseRefName
      headRefName
      isCrossRepository
      headRepositoryOwner {
        login
      }
      headRepository {
        sshUrl
        url
      }
    }
  }
}";

impl GitHub {
    /// A fork has pull requests of its own with the same numbers, so only remotes of the right repository count. Without
    /// one, those with the usual names have to do.
    pub async fn offered(
        &self,
        place: &Place,
        number: u64,
        remotes: &[(String, String)],
    ) -> Result<Offered, Failure> {
        let view = self.repository(place, None).await?;
        let there = view.as_ref().and_then(RepositoryView::repository);
        let there = there.ok_or_else(|| {
            let nowhere = "Unable to resolve GitHub repository for pull request checkout";
            Failure::Useless(nowhere.into())
        })?;
        let query = format!("query={QUESTION}");
        let owner = format!("owner={}", there.owner);
        let name = format!("name={}", there.name);
        let asked = format!("number={number}");
        let args = [
            "api", "graphql", "-f", &query, "-F", &owner, "-F", &name, "-F", &asked,
        ];
        let answer: Answer = self.program.read(&self.run(place, &args).await?, "{}")?;
        let found = answer.data.repository.pull_request;
        let offered = found.ok_or_else(not_found)?.offered(number)?;
        let is_there = |address: &str| {
            let address = Address::read(address);
            let repository = address.and_then(|address| address.repository());
            repository.is_some_and(|repository| repository.is(&there))
        };
        let remotes = remotes.iter().filter(|(_, address)| is_there(address));
        let mut remotes: Vec<&str> = remotes.map(|(name, _)| &**name).collect();
        if remotes.is_empty() {
            remotes = vec!["origin", "upstream"];
        }
        let at = remotes.into_iter().map(|remote| OfferedAt {
            remote: remote.to_owned(),
            reference: format!("refs/pull/{number}/head"),
        });
        Ok(Offered {
            at: at.collect(),
            ..offered
        })
    }
}

#[derive(Deserialize)]
struct Answer {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    repository: Holder,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Holder {
    pull_request: Option<Found>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    #[serde(default, deserialize_with = "lenient")]
    base_ref_name: String,
    #[serde(default, deserialize_with = "lenient")]
    head_ref_name: String,
    is_cross_repository: bool,
    head_repository_owner: Option<Owner>,
    head_repository: Option<Addresses>,
}

#[derive(Deserialize)]
struct Owner {
    #[serde(default, deserialize_with = "lenient")]
    login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Addresses {
    ssh_url: Option<String>,
    url: Option<String>,
}

impl Found {
    fn offered(self, number: u64) -> Result<Offered, Failure> {
        let filled = |text: Option<String>| text.filter(|text| !text.is_empty());
        let owner = self
            .head_repository_owner
            .map(|owner| owner.login.trim().to_owned());
        let owner = filled(owner);
        let (ssh, url) = match self.head_repository {
            Some(there) => (filled(there.ssh_url), filled(there.url)),
            None => (None, None),
        };
        let fork = self.is_cross_repository.then_some(());
        let untrusted = fork.map(|()| {
            let name = Fork::shown(owner.as_deref(), url.as_deref().or(ssh.as_deref()));
            Source::of_pull_request(HostKind::GitHub.id(), number, &name).ok_or_else(not_found)
        });
        Ok(Offered {
            number,
            head: self.head_ref_name.trim().to_owned(),
            base: self.base_ref_name.trim().to_owned(),
            at: vec![],
            untrusted: untrusted.transpose()?,
            fork: fork.map(|()| Fork {
                address: ssh.or(url),
                owner,
                keeps_name: false,
            }),
            has_branch: true,
        })
    }
}

fn not_found() -> Failure {
    Failure::Useless("Pull request not found".into())
}
