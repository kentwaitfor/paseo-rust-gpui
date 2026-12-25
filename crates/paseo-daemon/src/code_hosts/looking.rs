//! The regular looks at the pull requests that somebody follows.

use std::collections::HashSet;

use jiff::Timestamp;
use paseo_core::pull_requests::{Access, Outcome, PullRequest};
use paseo_core::remotes::{Address, HostKind};
use tokio::time::Instant;

use super::{CodeHosts, Failure, Question, Said, Server, Wanted, locked};
use crate::adapters::git::Report;

impl CodeHosts {
    /// From now on, only these folders get regular looks.
    pub fn follow(&self, folders: HashSet<String>) {
        let mut followed = locked(&self.followed);
        if *followed != folders {
            *followed = folders;
            drop(followed);
            self.wake.notify_one();
        }
    }

    pub fn followed(&self) -> HashSet<String> {
        locked(&self.followed).clone()
    }

    /// Whether the pull request of this folder is open, as far as it is known.
    pub fn has_open_one(&self, folder: &str) -> bool {
        let seen = locked(&self.seen);
        let request = seen
            .get(folder)
            .and_then(|seen| seen.said.pull_request.as_ref());
        request.is_some_and(PullRequest::is_open)
    }

    /// Whether there is nothing more to ask about this state of a folder.
    pub fn is_settled(&self, folder: &str, report: &Report) -> bool {
        let has_host = |remote: &String| Address::read(remote).is_some();
        report.branch.is_none()
            || !report.remote.as_ref().is_some_and(has_host)
            || self
                .known(folder, report)
                .is_some_and(|said| said.is_answer())
    }

    /// Finds out what the host at an address is. Until then nobody can look there.
    pub async fn settle_host(&self, folder: &str, question: Question) {
        let Some(address) = Address::read(&question.remote) else {
            return;
        };
        if self.server_at(&address).await.is_none() && self.last(folder, &question).is_none() {
            let said = Said::only(Some(&address.host), Access::SignedOut);
            self.remember(folder, question, said, None);
        }
    }

    /// Looks at the pull requests of folders on the same host. Also returns until when there should be no more looks.
    pub async fn look(
        &self,
        server: &Server,
        folders: Vec<(String, Question)>,
    ) -> (Vec<Outcome>, Option<Timestamp>) {
        let began = Instant::now();
        let wanted = folders.iter().filter_map(|(folder, question)| {
            let address = Address::read(&question.remote)?;
            Some(Wanted {
                place: server.place(folder, address),
                search: question.search.clone()?,
            })
        });
        let wanted: Vec<_> = wanted.collect();
        debug_assert_eq!(wanted.len(), folders.len(), "each can be asked about");
        let answers = self.kind(server.kind).pull_requests(&wanted).await;
        let each = folders.into_iter().zip(answers.each);
        let outcomes = each.map(|((folder, question), answer)| {
            self.hear(server.kind, &folder, question, answer, began)
        });
        (outcomes.collect(), answers.pause)
    }

    fn hear(
        &self,
        kind: HostKind,
        folder: &str,
        question: Question,
        answer: Result<Option<PullRequest>, Failure>,
        began: Instant,
    ) -> Outcome {
        let seen = |request: Option<&PullRequest>| Outcome::Seen {
            checks_run: request.is_some_and(PullRequest::has_running_checks),
        };
        // Somebody asked while this look went on, so that answer is newer.
        let newer = {
            let all = locked(&self.seen);
            let newer = all.get(folder).filter(|seen| seen.at > began);
            newer.map(|newer| seen(newer.said.pull_request.as_ref()))
        };
        if let Some(newer) = newer {
            return newer;
        }
        match answer {
            Ok(request) => {
                let outcome = seen(request.as_ref());
                let said = Said {
                    pull_request: request,
                    ..Said::only(Some(kind.id()), Access::SignedIn)
                };
                self.remember(folder, question, said, None);
                outcome
            }
            Err(failure) => {
                tracing::warn!(folder, %failure, "could not look at a pull request");
                if let Some(access) = failure.no_access() {
                    self.remember(folder, question, Said::only(Some(kind.id()), access), None);
                }
                Outcome::Failed
            }
        }
    }
}
