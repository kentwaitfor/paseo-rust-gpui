//! What a pull request says about its branch.

use paseo_core::git::provenance::repository_in;
use paseo_core::git::{Fork, Offered, Source};
use paseo_core::remotes::Repository;
use serde::Deserialize;

use super::command::read;
use super::reading::{RepositoryView, lenient};
use super::{Failure, GitHub, Place};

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
    /// The branch of a pull request, and the repository that it is offered to. Which remotes have that is for Git to
    /// say.
    pub async fn offered(
        &self,
        place: &Place,
        number: u64,
    ) -> Result<(Offered, Repository), Failure> {
        let view = self.repository(place, None).await?;
        let there = view.as_ref().and_then(RepositoryView::repository);
        let there = there.ok_or(Failure::NoRepositoryToCheckOut)?;
        let query = format!("query={QUESTION}");
        let owner = format!("owner={}", there.owner);
        let name = format!("name={}", there.name);
        let asked = format!("number={number}");
        let args = [
            "api", "graphql", "-f", &query, "-F", &owner, "-F", &name, "-F", &asked,
        ];
        let answer: Answer = read(&self.run(place, &args).await?, "{}")?;
        let found = answer.data.repository.pull_request;
        let offered = found.ok_or(Failure::NoPullRequest)?.offered(number)?;
        Ok((offered, there))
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
        let fork = match self.is_cross_repository {
            true => {
                let name = name_of(owner.as_deref(), url.as_ref().or(ssh.as_ref()));
                let source = Source::of_pull_request("github", number, &name);
                Some(Fork {
                    source: source.ok_or(Failure::NoPullRequest)?,
                    address: ssh.or(url),
                    owner,
                })
            }
            false => None,
        };
        Ok(Offered {
            number,
            head: self.head_ref_name.trim().to_owned(),
            base: self.base_ref_name.trim().to_owned(),
            reference: format!("refs/pull/{number}/head"),
            remotes: vec![],
            fork,
        })
    }
}

/// What the user sees as the name of a fork, which can be gone.
fn name_of(owner: Option<&str>, address: Option<&String>) -> String {
    let unknown = || "unknown repository".to_owned();
    let Some(address) = address else {
        return owner.map_or_else(unknown, str::to_owned);
    };
    let found = repository_in(address).unwrap_or_else(unknown);
    match (owner, found.rsplit_once('/')) {
        (Some(owner), Some((_, name))) => format!("{owner}/{name}"),
        (Some(owner), None) => format!("{owner}/{found}"),
        (None, _) => found,
    }
}
