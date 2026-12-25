//! Searches a code host.

use paseo_core::pull_requests::Access;
use paseo_core::tickets::{Kind, Ticket, sorted};

use super::acting::There;
use super::{CodeHosts, Failure};
use crate::adapters::github::Hosted;

impl CodeHosts {
    /// The issues and pull requests that match.
    pub async fn tickets(
        &self,
        there: &There,
        kinds: &[Kind],
        asked: &str,
        most: Option<i64>,
    ) -> Result<Vec<Ticket>, Failure> {
        let host = self.at(there);
        let rules = host.search_rules();
        let find = async |kind| match kinds.contains(&kind) {
            true => Some(host.tickets(&there.place, kind, asked, most).await),
            false => None,
        };
        let (issues, pull_requests) = tokio::join!(find(Kind::Issue), find(Kind::PullRequest));
        if let Some(failure) = failure(&[&issues, &pull_requests], rules.can_be_incomplete) {
            return Err(failure);
        }
        // Only what is left out in silence is missing now.
        let found = |found: Option<Result<_, _>>| found.and_then(Result::ok).unwrap_or_default();
        let number = asked.trim().parse().ok().filter(|_| rules.number_first);
        Ok(sorted(found(issues), found(pull_requests), number))
    }

    /// The repositories on github.com that match, or the user's own.
    pub async fn repositories(
        &self,
        folder: &str,
        query: &str,
        most: Option<i64>,
    ) -> Result<Vec<Hosted>, Failure> {
        self.github.repositories(folder, query, most).await
    }
}

/// Why there is nothing to show. If the user can read one kind and not the other, that one is shown.
fn failure(
    all: &[&Option<Result<Vec<Ticket>, Failure>>],
    can_be_incomplete: bool,
) -> Option<Failure> {
    let asked = all.iter().filter_map(|found| found.as_ref());
    let failures: Vec<&Failure> = asked
        .clone()
        .filter_map(|found| found.as_ref().err())
        .collect();
    let (no_access, others): (Vec<&Failure>, Vec<_>) = failures
        .into_iter()
        .partition(|failure| failure.no_access().is_some());
    if !no_access.is_empty() && no_access.len() == asked.count() {
        let is_missing = |failure: &&&Failure| failure.no_access() == Some(Access::NoProgram);
        let first = no_access.iter().find(is_missing).or(no_access.first());
        return first.map(|&failure| failure.clone());
    }
    others
        .first()
        .filter(|_| !can_be_incomplete)
        .map(|&failure| failure.clone())
}
