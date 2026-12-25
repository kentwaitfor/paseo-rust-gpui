//! Opens pull requests and merges them.

use paseo_core::pull_requests::{Action, Allowed, NewRequest};
use paseo_core::remotes::Repository;
use serde::Deserialize;

use super::command::read;
use super::reading::RepositoryView;
use super::{Failure, GitHub, Place};

/// A pull request that is there now.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Opened {
    #[serde(rename = "html_url")]
    pub url: String,
    pub number: u64,
}

impl GitHub {
    /// The branch has to be at `origin` already.
    pub async fn open(&self, place: &Place, new: &NewRequest) -> Result<Opened, Failure> {
        let (there, head) = match &place.origin {
            Some(origin) => {
                let there = self.chosen(place).await?.unwrap_or_else(|| origin.clone());
                let head = self.head_in(place, &there, origin, &new.head).await?;
                (there, head)
            }
            None => {
                let view = self.repository(place, None).await?;
                let there = view.as_ref().and_then(RepositoryView::repository);
                (there.ok_or(Failure::NoRepository)?, new.head.clone())
            }
        };
        let path = format!("repos/{there}/pulls");
        let title = format!("title={}", new.title);
        let head = format!("head={head}");
        let base = format!("base={}", new.base);
        let body = format!("body={}", new.body);
        let mut args = vec!["api", "-X", "POST", &path, "-f", &title, "-f", &head];
        args.extend(["-f", &base]);
        if !new.body.is_empty() {
            args.extend(["-f", &body]);
        }
        read(&self.run(place, &args).await?, "{}")
    }

    /// The repository that the user told `gh` to use, if there is one.
    async fn chosen(&self, place: &Place) -> Result<Option<Repository>, Failure> {
        match self.run(place, &["repo", "set-default", "--view"]).await {
            Ok(printed) => Ok(Repository::read(&printed)),
            Err(Failure::Refused { .. }) => Ok(None),
            Err(failure) => Err(failure),
        }
    }

    /// The name of a branch of `origin` as `there` knows it.
    async fn head_in(
        &self,
        place: &Place,
        there: &Repository,
        origin: &Repository,
        branch: &str,
    ) -> Result<String, Failure> {
        if origin.is(there) || branch.contains(':') {
            return Ok(branch.to_owned());
        }
        // The address still works after the repository has got another owner.
        let view = self.repository(place, Some(origin)).await?;
        let now = view.as_ref().and_then(RepositoryView::repository);
        let now = now.as_ref().unwrap_or(origin);
        Ok(match now.is(there) {
            true => branch.to_owned(),
            false => format!("{}:{branch}", now.owner),
        })
    }

    pub async fn act(&self, place: &Place, allowed: Allowed) -> Result<(), Failure> {
        let number = allowed.number().to_string();
        let (now, method) = match allowed.action() {
            Action::Merge(method) => (None, format!("--{method}")),
            Action::MergeWhenReady(method) => (Some("--auto"), format!("--{method}")),
            Action::DoNotMerge => (None, "--disable-auto".to_owned()),
        };
        let mut args = vec!["pr", "merge", &number];
        args.extend(now);
        args.push(&method);
        let call = self.call(place, &args).without_questions();
        call.run().await.map(drop)
    }
}
