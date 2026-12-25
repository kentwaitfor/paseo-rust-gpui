//! Searches the issues and pull requests of a repository.

use paseo_core::tickets::{Branches, Kind, Ticket};

use super::reading::{Listed, repository_at};
use super::{Failure, Gitea, Place};
use crate::adapters::host_program::moment;

/// What Paseo wants to know of each.
const OF_ISSUES: &str = "index,state,author,url,title,body,labels,comments,created,updated";
const OF_PULL_REQUESTS: &str =
    "index,state,author,url,title,body,mergeable,base,head,created,updated,labels,comments,ci";

/// The command for a list of all that are open. `limits` say how many.
pub fn list<'a>(kind: Kind, limits: &[&'a str]) -> Vec<&'a str> {
    let (what, fields) = match kind {
        Kind::Issue => ("issue", OF_ISSUES),
        Kind::PullRequest => ("pr", OF_PULL_REQUESTS),
    };
    let start = [
        what, "list", "--fields", fields, "--state", "open", "-o", "json",
    ];
    [&start, limits].concat()
}

impl Gitea {
    /// `tea` cannot search, so only titles count, and only of as many as were asked for.
    pub(super) async fn tickets(
        &self,
        place: &Place,
        kind: Kind,
        asked: &str,
        most: Option<i64>,
    ) -> Result<Vec<Ticket>, Failure> {
        let most = most.map(|most| most.to_string());
        let limits = most.as_deref().map(|most| ["--limit", most]);
        let limits = limits.as_ref().map_or(&[][..], |limits| limits);
        let printed = self.run(place, &list(kind, limits)).await?;
        let all: Vec<Listed> = self.program.read(&printed, "[]")?;
        let words = asked.trim().to_lowercase();
        let fits = |one: &Listed| one.title.to_lowercase().contains(&words);
        let found = all.into_iter().filter(fits);
        Ok(found.map(|one| one.ticket(kind)).collect())
    }
}

impl Listed {
    fn ticket(self, kind: Kind) -> Ticket {
        Ticket {
            number: self.number().unwrap_or(0),
            project: repository_at(&self.url).map(Into::into),
            state: self.state().into(),
            labels: self.labels(),
            branches: (kind == Kind::PullRequest).then(|| Branches {
                head: self.head().branch.to_owned(),
                base: self.base.clone(),
            }),
            title: self.title,
            url: self.url,
            body: Some(self.body).filter(|body| !body.is_empty()),
            updated: moment(Some(&self.updated)),
            updated_at: self.updated,
        }
    }
}
