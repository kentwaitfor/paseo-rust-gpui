//! Finds the pull request of a branch.

use futures_util::future::try_join_all;
use paseo_core::pull_requests::{Candidate, Facts, GitHubFacts, PullRequest, Search, pick};
use paseo_core::remotes::{ProjectPath, Repository};
use url::form_urlencoded;

use super::reading::{FactsAnswer, Found, Listed, RepositoryView};
use super::{Failure, GitHub, Place, now};

const FIELDS: &str = "number,url,title,state,isDraft,baseRefName,headRefName,headRefOid,updatedAt,mergedAt,reviewDecision,mergeable,headRepositoryOwner";
const CHECKS: &str = "statusCheckRollup";
/// How many pull requests of a branch in a fork are read whole. The others are older attempts.
const ATTEMPTS: usize = 3;

const FACTS: &str = "
query PullRequestStatusFacts($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    autoMergeAllowed
    mergeCommitAllowed
    squashMergeAllowed
    rebaseMergeAllowed
    viewerDefaultMergeMethod
    pullRequest(number: $number) {
      mergeStateStatus
      autoMergeRequest {
        enabledAt
        mergeMethod
        enabledBy {
          login
        }
      }
      viewerCanEnableAutoMerge
      viewerCanDisableAutoMerge
      viewerCanMergeAsAdmin
      viewerCanUpdateBranch
      isMergeQueueEnabled
      isInMergeQueue
    }
  }
}";

impl GitHub {
    /// `None` if the branch has none. On the main branch, only an open one counts.
    pub async fn pull_request(
        &self,
        place: &Place,
        search: &Search,
    ) -> Result<Option<PullRequest>, Failure> {
        let Some((mut found, view)) = self.find(place, search).await? else {
            return Ok(None);
        };
        if !found.is_open() {
            let main = self.main_branch(place, view).await?;
            if main.as_deref() == Some(&search.local) {
                return Ok(None);
            }
        }
        if let (Some(repository), Some(number)) = (&found.repository, found.number) {
            let facts = self.facts(place, repository, number).await?;
            found.facts = facts.map(Facts::GitHub);
        }
        Ok(Some(found))
    }

    /// Also returns what was read about the repository, if that was necessary.
    async fn find(
        &self,
        place: &Place,
        search: &Search,
    ) -> Result<Option<(PullRequest, Option<View>)>, Failure> {
        let Search { branch, commit, .. } = search;
        let commit = commit.as_deref();
        // What `gh` itself takes for the pull request of this folder.
        let own = self.view(place, branch, &["pr", "view"]).await?;
        let picked = |candidates, owner: Option<&str>| {
            pick(candidates, branch, owner, commit).map(|one| one.pull_request)
        };
        let first = own.iter().cloned().collect();
        let first = picked(first, search.owner.as_deref());
        if first.as_ref().is_some_and(PullRequest::is_open) {
            return Ok(first.map(|found| (found, None)));
        }
        let own = own.filter(|_| first.is_some());

        let (view, owner) = match &search.owner {
            Some(owner) => (None, owner.clone()),
            None => {
                let view = self.repository(place, None).await?;
                let owner = view
                    .as_ref()
                    .and_then(|view| view.owner().map(str::to_owned));
                let Some(owner) = owner else {
                    return Ok(first.map(|found| (found, Some(view))));
                };
                if let Some(parent) = view.as_ref().and_then(RepositoryView::parent) {
                    let mut candidates = self.of_fork(place, search, &owner, &parent).await?;
                    candidates.extend(own);
                    return Ok(picked(candidates, None).map(|found| (found, Some(view))));
                }
                (Some(view), owner)
            }
        };
        let mut candidates = self.list(place, branch).await?;
        candidates.extend(own);
        Ok(picked(candidates, Some(&owner)).map(|found| (found, view)))
    }

    /// The pull requests of a branch in a fork are in the repository that it was copied from. Only GitHub's own list
    /// tells them from those of other forks that have a branch of the same name.
    async fn of_fork(
        &self,
        place: &Place,
        search: &Search,
        owner: &str,
        parent: &Repository,
    ) -> Result<Vec<Candidate>, Failure> {
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("state", "all")
            .append_pair("per_page", "100")
            .append_pair("head", &format!("{owner}:{}", search.branch))
            .finish();
        let path = format!("repos/{parent}/pulls?{query}");
        let listed: Vec<Listed> = self
            .program
            .read(&self.run(place, &["api", &path]).await?, "[]")?;
        // The one that is checked out can be an old attempt.
        let (mut first, others): (Vec<_>, Vec<_>) = listed
            .into_iter()
            .partition(|one| one.has(search.commit.as_deref()));
        first.extend(others);
        let parent = parent.to_string();
        let views = first.iter().take(ATTEMPTS).map(async |one| {
            let number = one.number.to_string();
            let args = ["pr", "view", &number, "--repo", &parent];
            self.view(place, &search.branch, &args).await
        });
        let found = try_join_all(views).await?.into_iter().flatten();
        Ok(found
            .filter(|one| one.owner.as_deref() == Some(owner))
            .collect())
    }

    async fn view(
        &self,
        place: &Place,
        branch: &str,
        args: &[&str],
    ) -> Result<Option<Candidate>, Failure> {
        let Some(printed) = self.with_checks(place, args).await? else {
            return Ok(None);
        };
        Ok(self
            .program
            .read::<Found>(&printed, "{}")?
            .candidate(branch, now()))
    }

    async fn list(&self, place: &Place, branch: &str) -> Result<Vec<Candidate>, Failure> {
        let args = [
            "pr", "list", "--state", "all", "--head", branch, "--limit", "10",
        ];
        let Some(printed) = self.with_checks(place, &args).await? else {
            return Ok(vec![]);
        };
        let found: Vec<Found> = self.program.read(&printed, "[]")?;
        let candidates = found.into_iter();
        Ok(candidates
            .filter_map(|one| one.candidate(branch, now()))
            .collect())
    }

    /// `None` if there is no such pull request. Leaves the checks out if the user may not see them.
    async fn with_checks(&self, place: &Place, args: &[&str]) -> Result<Option<String>, Failure> {
        let all = format!("{FIELDS},{CHECKS}");
        let ask = async |fields: &str| self.run(place, &[args, &["--json", fields]].concat()).await;
        let printed = match ask(&all).await {
            Err(failure) if failure.says("statuscheckrollup") => ask(FIELDS).await,
            printed => printed,
        };
        match printed {
            Err(failure) if failure.says("no pull requests found") => Ok(None),
            printed => printed.map(Some),
        }
    }

    /// `None` if `gh` cannot say. Without a name it chooses the repository of the folder.
    pub(super) async fn repository(
        &self,
        place: &Place,
        name: Option<&Repository>,
    ) -> Result<View, Failure> {
        let name = name.map(ToString::to_string);
        let mut args = vec!["repo", "view"];
        args.extend(name.as_deref());
        args.extend(["--json", "owner,name,parent,defaultBranchRef"]);
        let view = self.run(place, &args).await;
        match view.and_then(|printed| self.program.read(&printed, "{}")) {
            Ok(view) => Ok(Some(view)),
            Err(failure) if failure.is_about_the_question() => Ok(None),
            Err(failure) => Err(failure),
        }
    }

    pub async fn view_of(
        &self,
        place: &Place,
        repository: &Repository,
    ) -> Result<RepositoryView, Failure> {
        let name = repository.to_string();
        let args = [
            "repo",
            "view",
            &name,
            "--json",
            "owner,name,parent,defaultBranchRef",
        ];
        self.program.read(&self.run(place, &args).await?, "{}")
    }

    /// The main branch at `origin`. `view` is the repository that `gh` chose, if it was read before.
    async fn main_branch(
        &self,
        place: &Place,
        view: Option<View>,
    ) -> Result<Option<String>, Failure> {
        let origin = self.origin(place).await;
        let chosen = view.as_ref().and_then(Option::as_ref);
        let chosen = chosen.and_then(RepositoryView::repository);
        let view = match (&origin, &chosen, view) {
            (Some(origin), Some(chosen), Some(view)) if origin.is(chosen) => view,
            (None, _, Some(view)) => view,
            (None, _, None) => self.repository(place, None).await?,
            (Some(_), _, _) => self.repository(place, origin.as_ref()).await?,
        };
        Ok(view.and_then(|view| view.main_branch().map(str::to_owned)))
    }

    /// The repository at `origin`. On a company's own GitHub, `None` if the user chose another one for `gh`, because it
    /// may have nothing to do with this one.
    pub async fn origin(&self, place: &Place) -> Option<Repository> {
        let origin = place.repository()?;
        if place.host.is_none() {
            return Some(origin);
        }
        let chosen = self.run(place, &["repo", "set-default", "--view"]).await;
        let is_other = match Repository::read(&chosen.ok()?) {
            Some(chosen) => !chosen.is(&origin),
            None => false,
        };
        (!is_other).then_some(origin)
    }

    /// `None` if GitHub does not say.
    async fn facts(
        &self,
        place: &Place,
        repository: &ProjectPath,
        number: u64,
    ) -> Result<Option<GitHubFacts>, Failure> {
        let query = format!("query={FACTS}");
        let owner = format!("owner={}", repository.owner());
        let name = format!("name={}", repository.name());
        let number = format!("number={number}");
        let args = [
            "api", "graphql", "-f", &query, "-F", &owner, "-F", &name, "-F", &number,
        ];
        let answer = self.run(place, &args).await;
        match answer.and_then(|printed| self.program.read::<FactsAnswer>(&printed, "{}")) {
            Ok(answer) => Ok(answer.facts()),
            Err(failure) if failure.is_about_the_question() => Ok(None),
            Err(failure) => Err(failure),
        }
    }
}

/// What `gh` said about a repository, or that it could not.
pub(super) type View = Option<RepositoryView>;
