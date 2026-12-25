//! Searches the issues and merge requests of a project.

use std::collections::HashSet;

use futures_util::try_join;
use paseo_core::tickets::{Branches, Kind, Ticket, number};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::reading::{MergeRequest, References};
use super::{Failure, GitLab, Place};
use crate::adapters::host_program::{moment, not_null};

impl GitLab {
    pub(super) async fn tickets(
        &self,
        place: &Place,
        kind: Kind,
        asked: &str,
        most: Option<i64>,
    ) -> Result<Vec<Ticket>, Failure> {
        match kind {
            // The same flag means something else for issues.
            Kind::Issue => {
                let names = ["issue", "-O", "issues"];
                self.search::<Issue>(place, names, asked, most).await
            }
            Kind::PullRequest => {
                let names = ["mr", "-F", "merge_requests"];
                self.search::<MergeRequest>(place, names, asked, most).await
            }
        }
    }

    async fn search<T: DeserializeOwned + Into<Ticket>>(
        &self,
        place: &Place,
        [list, format, resource]: [&str; 3],
        asked: &str,
        most: Option<i64>,
    ) -> Result<Vec<Ticket>, Failure> {
        let asked = asked.trim();
        let limit = most.map(|most| most.to_string());
        let mut args = vec![list, "list", format, "json"];
        if !asked.is_empty() {
            args.extend(["--search", asked]);
        }
        if let Some(limit) = &limit {
            args.extend(["-P", limit]);
        }
        let by_text = self.ask::<Vec<T>>(place, &args);
        if number(asked).is_none() {
            return Ok(by_text.await?.into_iter().map(Into::into).collect());
        }
        // GitLab does not look at the numbers when it searches.
        let path = format!("projects/:id/{resource}?state=opened&iids[]={asked}");
        let by_number = ["api", &path];
        let by_number = self.ask::<Vec<T>>(place, &by_number);
        let (by_number, by_text) = try_join!(by_number, by_text)?;
        let all = by_number.into_iter().chain(by_text).map(Into::into);
        let mut seen = HashSet::new();
        let mut all: Vec<Ticket> = all.filter(|one: &Ticket| seen.insert(one.number)).collect();
        if let Some(most) = most {
            all.truncate(usize::try_from(most).unwrap_or(0));
        }
        Ok(all)
    }
}

#[derive(Deserialize)]
struct Issue {
    iid: u64,
    title: String,
    web_url: String,
    state: String,
    description: Option<String>,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    updated_at: String,
    #[serde(default, deserialize_with = "not_null")]
    references: Option<References>,
}

impl From<Issue> for Ticket {
    fn from(issue: Issue) -> Self {
        Self {
            number: issue.iid,
            title: issue.title,
            url: issue.web_url,
            project: issue.references.and_then(|it| it.project()),
            state: issue.state,
            body: issue.description,
            labels: issue.labels,
            branches: None,
            updated: moment(Some(&issue.updated_at)),
            updated_at: issue.updated_at,
        }
    }
}

impl From<MergeRequest> for Ticket {
    fn from(request: MergeRequest) -> Self {
        Self {
            number: request.iid,
            project: request.project(),
            state: request.state().into(),
            title: request.title,
            url: request.web_url,
            body: request.description,
            labels: request.labels,
            branches: Some(Branches {
                base: request.target_branch,
                head: request.source_branch,
            }),
            updated: moment(Some(&request.updated_at)),
            updated_at: request.updated_at,
        }
    }
}
