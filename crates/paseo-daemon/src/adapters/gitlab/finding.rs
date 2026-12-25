//! Finds the merge request of a branch.

use paseo_core::pull_requests::{PullRequest, Search};
use paseo_core::remotes::ProjectPath;

use super::reading::{Approvals, MergeRequest, Project};
use super::{Failure, GitLab, Place};

impl GitLab {
    pub(super) async fn merge_request(
        &self,
        place: &Place,
        number: u64,
    ) -> Result<MergeRequest, Failure> {
        let number = number.to_string();
        self.ask(place, &["mr", "view", &number, "-F", "json"])
            .await
    }

    pub(super) async fn find(
        &self,
        place: &Place,
        search: &Search,
    ) -> Result<Option<PullRequest>, Failure> {
        let Some(found) = self.of_branch(place, search).await? else {
            return Ok(None);
        };
        if !found.is_open() {
            // It is shown if GitLab does not say what the main branch is.
            let project = self.project(place).await.ok().flatten();
            let main = project.and_then(|project| project.default_branch);
            if main.as_deref() == Some(&search.local) {
                return Ok(None);
            }
        }
        let (approvals, pipeline) = futures_util::join!(
            self.approvals(place, &found),
            self.pipeline_of(place, &found)
        );
        Ok(Some(
            found.pull_request(approvals.as_ref(), pipeline?.as_ref()),
        ))
    }

    /// Best an open one, then the one with the commit that is checked out, then the newest.
    async fn of_branch(
        &self,
        place: &Place,
        search: &Search,
    ) -> Result<Option<MergeRequest>, Failure> {
        let args = [
            "mr",
            "list",
            "--all",
            "--source-branch",
            &search.branch,
            "--order",
            "updated_at",
            "--sort",
            "desc",
            "--per-page",
            "100",
            "-F",
            "json",
        ];
        let mut found: Vec<MergeRequest> = self.ask(place, &args).await?;
        found.retain(|one| one.source_branch == search.branch);
        let has_commit = |one: &&MergeRequest| search.commit.is_some() && one.sha == search.commit;
        let best = found.iter().find(|one| one.is_open());
        let best = best.or_else(|| found.iter().find(has_commit));
        match best.or(found.first()) {
            Some(best) => self.merge_request(place, best.iid).await.map(Some),
            None => Ok(None),
        }
    }

    /// Nobody misses them on a GitLab that does not have them.
    async fn approvals(&self, place: &Place, of: &MergeRequest) -> Option<Approvals> {
        let project = of.project()?.encoded();
        let path = format!("projects/{project}/merge_requests/{}/approvals", of.iid);
        self.ask(place, &["api", &path]).await.ok()
    }

    /// The project at `origin`.
    pub(super) async fn project(&self, place: &Place) -> Result<Option<Project>, Failure> {
        let path = place.origin.as_ref();
        let Some(path) = path.and_then(|origin| ProjectPath::read(&origin.path)) else {
            return Ok(None);
        };
        let path = format!("projects/{}", path.encoded());
        self.ask(place, &["api", &path]).await.map(Some)
    }
}
