//! Searches a code host.

use paseo_core::pull_requests::Access;
use paseo_core::tickets::{Kind, Ticket, newest_first, query};

use super::acting::There;
use super::{CodeHosts, no_access};
use crate::adapters::github::{Failure, Hosted, Place};

/// How many tickets of each kind are shown if nobody says it.
const USUAL: i64 = 20;

/// What makes a search the same one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Asked {
    pub folder: String,
    kind: Kind,
    query: String,
    most: i64,
}

impl There {
    /// github.com itself, for whoever runs `gh` in a folder that has no code host.
    pub fn github(folder: &str) -> Self {
        Self(Place {
            folder: folder.to_owned(),
            host: None,
            origin: None,
        })
    }
}

impl CodeHosts {
    /// The issues and pull requests that match. As in Paseo, a kind that cannot be read is left out without a word,
    /// unless the user cannot ask at all.
    pub async fn tickets(
        &self,
        there: &There,
        kinds: &[Kind],
        asked: &str,
        most: Option<i64>,
    ) -> Result<Vec<Ticket>, Access> {
        let query = query(asked, there.0.host.as_deref());
        let find = async |kind| match kinds.contains(&kind) {
            true => Some(self.tickets_of(there, kind, query, most).await),
            false => None,
        };
        let (issues, pull_requests) = tokio::join!(find(Kind::Issue), find(Kind::PullRequest));
        let failures = [&issues, &pull_requests].into_iter().flatten();
        let access: Vec<Option<Access>> = failures
            .map(|found| found.as_ref().err().and_then(no_access))
            .collect();
        if !access.is_empty() && access.iter().all(Option::is_some) {
            let is_missing = access.contains(&Some(Access::NoProgram));
            return Err(match is_missing {
                true => Access::NoProgram,
                false => Access::SignedOut,
            });
        }
        let found = |found: Option<Result<_, Failure>>| found.and_then(Result::ok);
        Ok(newest_first(
            found(issues).unwrap_or_default(),
            found(pull_requests).unwrap_or_default(),
        ))
    }

    async fn tickets_of(
        &self,
        there: &There,
        kind: Kind,
        query: &str,
        most: Option<i64>,
    ) -> Result<Vec<Ticket>, Failure> {
        let most = most.unwrap_or(USUAL);
        let asked = Asked {
            folder: there.0.folder.clone(),
            kind,
            query: query.to_owned(),
            most,
        };
        let ask = async || self.github.tickets(&there.0, kind, query, most).await;
        self.searches.get(asked, ask).await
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
