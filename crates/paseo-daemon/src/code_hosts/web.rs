//! Where a repository is on the web, so that clients can make links to it.

use std::time::Duration;

use paseo_core::remotes::{Address, HostKind, ProjectPath, Transport};
use tokio::time::Instant;

use super::{Chore, CodeHosts, Question, Said, Server, locked};
use crate::adapters::git::Report;

/// How long to wait after a failure.
const LATER: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Web {
    pub host: String,
    /// The repository that this one was copied from. The numbers of issues and pull requests mean those there.
    pub origin: Option<ProjectPath>,
}

pub(super) struct Origin {
    found: Option<ProjectPath>,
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
            let kind = Address::read(&question.remote);
            let kind = kind.and_then(|address| HostKind::of(&address.host));
            // As in Paseo, the kind of host is not there for a moment after a change.
            let seen = locked(&self.seen);
            let is_change = seen
                .get(folder)
                .is_some_and(|seen| seen.question.remote == question.remote);
            Said {
                host: kind.filter(|_| !is_change).map(|kind| kind.id().to_owned()),
                ..Said::none()
            }
        });
        let server = self.settled_host(&question).flatten();
        let web = server.map(|server| Web {
            host: match HostKind::of(&server.host) {
                Some(HostKind::GitHub) => "github.com".into(),
                Some(HostKind::GitLab) | None => server.host,
            },
            origin: locked(&self.origins)
                .get(&question.remote)
                .and_then(|origin| origin.found.clone()),
        });
        (said, web)
    }

    /// The host at this address, if it is of a kind that we know. The outer `None` means that nobody knows yet.
    pub fn settled_host(&self, question: &Question) -> Option<Option<Server>> {
        let Some(address) = Address::read(&question.remote) else {
            return Some(None);
        };
        let known = |host: &str| {
            let host = host.to_owned();
            HostKind::of(&host).map(|kind| Server { kind, host })
        };
        if let Some(server) = known(&address.host) {
            return Some(Some(server));
        }
        let host = match address.transport {
            Transport::Web => address.host,
            Transport::Ssh => locked(&self.names).get(&address.host)?.clone(),
        };
        if let Some(server) = known(&host) {
            return Some(Some(server));
        }
        let (kind, _) = *locked(&self.hosts).get(&host)?;
        Some(kind.map(|kind| Server { kind, host }))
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
        let Some(server) = self.server_at(&address).await else {
            return;
        };
        let place = server.place(folder, address);
        let found = self.kind(server.kind).parent(&place).await;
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
