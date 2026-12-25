//! Finds the pull request of a branch.

use paseo_core::pull_requests::{PullRequest, Search};
use paseo_core::remotes::Repository;

use super::reading::{Found, Listed, RepositoryView, Viewed};
use super::{Failure, Gitea, Manner, Of, Place, path_of};
use crate::adapters::git;

/// How many pull requests come at once.
const PAGE: usize = 50;
/// How far to look for an open one.
const MOST_PAGES: usize = 4;
/// What Paseo wants to know of each.
const FIELDS: &str =
    "index,state,author,url,title,body,mergeable,base,head,created,updated,labels,comments,ci";

impl Gitea {
    pub(super) async fn view(&self, place: &Place, number: u64) -> Result<Viewed, Failure> {
        let number = number.to_string();
        let printed = self.run(place, &["pr", &number, "-o", "json"]).await?;
        self.program.read(&printed, "")
    }

    pub(super) async fn find(
        &self,
        place: &Place,
        search: &Search,
    ) -> Result<Option<PullRequest>, Failure> {
        let found = match self.open_one(place, &search.branch).await? {
            Some(found) => Some(found),
            None => {
                let commit = search.commit.as_deref();
                let found =
                    self.recent(place, Manner::Shared, &search.branch, commit, &search.local);
                found.await?
            }
        };
        let Some(found) = found else {
            return Ok(None);
        };
        let checks = match found.repository() {
            Some(there) => match self.checks(place, &there, &found.head.sha).await {
                Err(failure @ Failure::Busy { .. }) => return Err(failure),
                // The rest is still of use.
                checks => checks.unwrap_or_default(),
            },
            None => vec![],
        };
        Ok(Some(found.pull_request(checks)))
    }

    async fn open_one(&self, place: &Place, branch: &str) -> Result<Option<Found>, Failure> {
        let repository = place.repository();
        let path = path_of(repository.as_ref());
        for page in 1..=MOST_PAGES {
            let path = format!("{path}/pulls?state=open&limit={PAGE}&page={page}");
            let all: Vec<Found> = self.list(place, Manner::Shared, &path).await?;
            let is_last = all.len() < PAGE;
            let fits = |one: &Found| one.is(branch, owner(repository.as_ref()));
            let found = all.into_iter().find(fits);
            if found.is_some() || is_last {
                return Ok(found);
            }
        }
        Ok(None)
    }

    /// Looks at those that changed last. One with the commit that is checked out also counts if it comes from a fork.
    async fn recent(
        &self,
        place: &Place,
        manner: Manner,
        branch: &str,
        commit: Option<&str>,
        local: &str,
    ) -> Result<Option<Found>, Failure> {
        let repository = place.repository();
        let path = path_of(repository.as_ref());
        let recent = format!("{path}/pulls?state=all&sort=recentupdate&page=1&limit={PAGE}");
        let mut all: Vec<Found> = self.list(place, manner, &recent).await?;
        let has_commit = |one: &Found| commit == Some(&one.head.sha);
        all.retain(|one| one.is(branch, owner(repository.as_ref())) || has_commit(one));
        let best = all.iter().position(Found::is_open);
        let best = best
            .or_else(|| all.iter().position(has_commit))
            .unwrap_or(0);
        if best >= all.len() {
            return Ok(None);
        }
        let best = all.swap_remove(best);
        if !best.is_open() {
            let repository = self.get::<RepositoryView>(place, manner, &path).await;
            let main = match repository {
                Err(failure @ Failure::Busy { .. }) => return Err(failure),
                // It is shown if the host does not say what the main branch is.
                repository => repository.ok().and_then(|it| it.default_branch),
            };
            if main.as_deref() == Some(local) {
                return Ok(None);
            }
        }
        Ok(Some(best))
    }

    /// The newest commit of a pull request, or else of that for the branch that is checked out.
    pub(super) async fn newest_commit(
        &self,
        place: &Place,
        number: Option<u64>,
    ) -> Result<String, Failure> {
        let of = match number {
            Some(number) => Of::Number(number),
            None => {
                let branch = git::shown_branch(&place.folder).await;
                let nothing = "Gitea check details require a current branch";
                Of::Branch(branch.ok_or_else(|| Failure::Useless(nothing.into()))?)
            }
        };
        let ask = async || {
            let number = match &of {
                Of::Number(number) => *number,
                Of::Branch(branch) => self.number_of(place, branch).await?.ok_or_else(|| {
                    let missing = format!("Gitea pull request for branch {branch} was not found");
                    Failure::Useless(missing)
                })?,
            };
            let viewed = self.view(place, number).await?;
            let commit = viewed.head_sha.filter(|commit| !commit.is_empty());
            commit.ok_or_else(|| {
                let missing = format!("Gitea pull request #{number} did not include a head SHA");
                Failure::Useless(missing)
            })
        };
        let key = (place.folder.clone(), of.clone());
        self.commits.get(key, ask).await
    }

    async fn number_of(&self, place: &Place, branch: &str) -> Result<Option<u64>, Failure> {
        let repository = place.repository();
        let limit = PAGE.to_string();
        for page in 1..=MOST_PAGES {
            let page = page.to_string();
            let args = [
                "pr", "list", "--fields", FIELDS, "--state", "open", "-o", "json", "--limit",
                &limit, "--page", &page,
            ];
            let printed = self.run(place, &args).await?;
            let all: Vec<Listed> = self.program.read(&printed, "[]")?;
            let fits = |one: &&Listed| one.is(branch, owner(repository.as_ref()));
            if let Some(found) = all.iter().find(fits) {
                return Ok(found.number());
            }
            if all.len() < PAGE {
                break;
            }
        }
        let recent = self.recent(place, Manner::Plain, branch, None, branch);
        Ok(recent.await?.map(|found| found.number))
    }
}

/// Who has the branches that belong to this repository.
fn owner(repository: Option<&Repository>) -> Option<&str> {
    repository.map(|repository| &*repository.owner)
}
