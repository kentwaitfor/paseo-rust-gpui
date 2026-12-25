//! Where a repository is on the web, so that clients can make links to it.

use std::time::Duration;

use paseo_core::remotes::{Address, Repository, Transport, is_github};
use tokio::time::Instant;

use super::{Chore, CodeHosts, GITHUB, Question, Said, locked, place};
use crate::adapters::git::Report;

/// How long to wait after a failure.
const LATER: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Web {
    pub host: String,
    /// The repository that this one was copied from. The numbers of issues and pull requests mean those there.
    pub origin: Option<Repository>,
}

pub(super) struct Origin {
    found: Option<Repository>,
    /// When to look. `None` while somebody does, and once it is known.
    due: Option<Instant>,
}

impl CodeHosts {
    /// What to show about a folder, as far as it is known.
    pub fn shown(&self, folder: &str, report: &Report) -> (Said, Option<Web>) {
        let Some(question) = Question::about(report) else {
            return (Said::none(), None);
        };
        let said = self.known(folder, report).unwrap_or_else(|| {
            let is_github =
                Address::read(&question.remote).is_some_and(|address| is_github(&address.host));
            // As in Paseo, the kind of host is not there for a moment after a change.
            let seen = locked(&self.seen);
            let is_change = seen
                .get(folder)
                .is_some_and(|seen| seen.question.remote == question.remote);
            Said {
                host: (is_github && !is_change).then(|| GITHUB.to_owned()),
                ..Said::none()
            }
        });
        let host = self.settled_host(&question).flatten();
        let web = host.map(|host| Web {
            host: match is_github(&host) {
                true => "github.com".into(),
                false => host,
            },
            origin: locked(&self.origins)
                .get(&question.remote)
                .and_then(|origin| origin.found.clone()),
        });
        (said, web)
    }

    /// The host with a GitHub, if there is one at this address. The outer `None` means that nobody knows yet.
    pub fn settled_host(&self, question: &Question) -> Option<Option<String>> {
        let Some(address) = Address::read(&question.remote) else {
            return Some(None);
        };
        if is_github(&address.host) {
            return Some(Some(address.host));
        }
        let host = match address.transport {
            Transport::Web => address.host,
            Transport::Ssh => locked(&self.names).get(&address.host)?.clone(),
        };
        if is_github(&host) {
            return Some(Some(host));
        }
        let (is_one, _) = *locked(&self.hosts).get(&host)?;
        Some(is_one.then_some(host))
    }

    /// Has the origin of the repository looked up, if that is due.
    pub(super) fn want_origin(&self, folder: &str, question: &Question) {
        if self.settled_host(question).flatten().is_none() {
            return;
        }
        {
            let mut origins = locked(&self.origins);
            let origin = origins
                .entry(question.remote.clone())
                .or_insert_with(|| Origin {
                    found: None,
                    due: Some(Instant::now()),
                });
            if origin.due.is_none_or(|due| due > Instant::now()) {
                return;
            }
            origin.due = None;
        }
        self.leave(Chore::FindOrigin {
            folder: folder.to_owned(),
            remote: question.remote.clone(),
        });
    }

    pub async fn find_origin(&self, folder: &str, remote: &str) {
        let Some(address) = Address::read(remote) else {
            return;
        };
        let Some(host) = self.github_at(&address).await else {
            return;
        };
        let place = place(folder, &address, host);
        let found = self.github.parent(&place).await;
        let is_known = matches!(found, Ok(Some(_)));
        // The links work without it, too.
        let origin = match found {
            Ok(found) => Origin { found, due: None },
            Err(_) => Origin {
                found: None,
                due: Some(Instant::now() + LATER),
            },
        };
        locked(&self.origins).insert(remote.to_owned(), origin);
        if is_known {
            let seen = locked(&self.seen);
            let there = seen
                .iter()
                .filter(|(_, seen)| seen.question.remote == remote);
            let there: Vec<String> = there.map(|(folder, _)| folder.clone()).collect();
            drop(seen);
            for folder in there {
                self.leave(Chore::Tell(folder));
            }
        }
    }
}
