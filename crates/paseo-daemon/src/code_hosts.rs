//! What code hosts say about the branches that are checked out.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use paseo_core::git::Offered;
use paseo_core::pull_requests::{Access, CheckDetails, NoTimeline, PullRequest, Search, Timeline};
use paseo_core::remotes::{Address, Transport, is_github};
use paseo_core::tickets::Ticket;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::adapters::git::Report;
use crate::adapters::github::{self, Failure, GitHub};
use crate::adapters::ssh;

mod acting;
mod details;
mod kept;
mod looking;
mod offers;
mod searching;
mod web;

pub use acting::There;
pub use details::AskedCheck;
use kept::Kept;
pub use web::Web;

/// How long an answer counts for somebody who asks about a folder that nobody follows.
const FRESH: Duration = Duration::from_secs(30);
/// Paseo's name for this kind of host.
const GITHUB: &str = "github";
/// How long to remember that a host is not one that we know. The user can sign in on it later.
const UNKNOWN: Duration = Duration::from_secs(60);
/// How long an address counts for whoever wants to do something, also if it is another one since. Paseo does this too.
const REMEMBERED: Duration = Duration::from_secs(60);
/// How long an answer is kept after somebody asked for it.
const KEPT: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
pub struct CodeHosts {
    github: GitHub,
    /// When each host was asked, and whether it is a GitHub.
    hosts: Mutex<HashMap<String, (bool, Instant)>>,
    /// What the names in addresses for SSH stand for.
    names: Mutex<HashMap<String, String>>,
    /// The last answers, by folder.
    seen: Mutex<HashMap<String, Seen>>,
    /// Who asks about a folder now. The others wait for that answer.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Where the repositories at these addresses were copied from.
    origins: Mutex<HashMap<String, web::Origin>>,
    /// The folders that need regular looks.
    followed: Mutex<HashSet<String>>,
    /// The addresses of `origin` that were used last to do something, by folder.
    addresses: Mutex<HashMap<String, (Option<String>, Instant)>>,
    timelines: Kept<(String, u64), Result<Timeline, NoTimeline>>,
    checks: Kept<AskedCheck, CheckDetails>,
    offers: Kept<(String, u64), Offered>,
    searches: Kept<searching::Asked, Vec<Ticket>>,
    chores: Mutex<Vec<Chore>>,
    /// Tells whoever does the chores that there is something new.
    pub wake: Notify,
}

/// Something to do after an answer, for which nobody waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chore {
    /// Clients should hear of what is new about this folder.
    Tell(String),
    /// The answer about this folder is old.
    Renew(String),
    FindOrigin {
        folder: String,
        remote: String,
    },
}

/// What a code host says about a checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// Paseo's name for the kind of host, or the host itself if it is of no kind that we know.
    pub host: Option<String>,
    pub access: Access,
    pub pull_request: Option<PullRequest>,
    /// Why there is no answer, if it has nothing to do with the sign-in.
    pub error: Option<String>,
}

impl Said {
    fn only(host: Option<&str>, access: Access) -> Self {
        Self {
            host: host.map(str::to_owned),
            access,
            pull_request: None,
            error: None,
        }
    }

    /// There is no code host to ask.
    pub fn none() -> Self {
        Self::only(None, Access::NoRemote)
    }

    /// The host had an answer, and be it that the user is not signed in.
    pub fn is_answer(&self) -> bool {
        self.error.is_none() && self.access != Access::Failed
    }
}

/// What the answer depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The address of `origin`.
    remote: String,
    search: Option<Search>,
    is_made_by_paseo: bool,
}

impl Question {
    /// `None` without a remote.
    pub fn about(report: &Report) -> Option<Self> {
        Some(Self {
            remote: report.remote.clone()?,
            search: report.search.clone(),
            is_made_by_paseo: report.is_made_by_paseo,
        })
    }

    /// Whether there can be a pull request for it.
    pub fn is_about_a_branch(&self) -> bool {
        self.search.is_some() && Address::read(&self.remote).is_some()
    }
}

struct Seen {
    question: Question,
    said: Said,
    /// The last one without a failure.
    last_good: Option<Said>,
    at: Instant,
}

/// How much somebody wants an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    /// An answer that is there will do.
    Any,
    New,
    /// Something was done, so nothing from before counts. Also a failure is news then.
    Certain,
}

impl CodeHosts {
    /// The answer for this state of a folder, if it is known. It can be an old one.
    pub fn known(&self, folder: &str, report: &Report) -> Option<Said> {
        let Some(question) = Question::about(report) else {
            return Some(Said::none());
        };
        self.last(folder, &question).map(|(said, _)| said)
    }

    /// Asks, unless there is an answer.
    pub async fn ask(&self, folder: &str, report: &Report) -> Said {
        let Some(question) = Question::about(report) else {
            return Said::none();
        };
        match self.last(folder, &question) {
            Some((said, at)) if said.is_answer() => {
                if at.elapsed() > FRESH && !locked(&self.followed).contains(folder) {
                    self.leave(Chore::Renew(folder.to_owned()));
                }
                said
            }
            _ => self.answer(folder, question, Need::Any).await,
        }
    }

    /// Asks also if there is an answer.
    pub async fn renew(&self, folder: &str, report: &Report) {
        if let Some(question) = Question::about(report) {
            self.answer(folder, question, Need::New).await;
        }
    }

    /// Asks in any case, because something was done.
    pub async fn ask_again(&self, folder: &str, report: &Report) -> Said {
        match Question::about(report) {
            Some(question) => self.answer(folder, question, Need::Certain).await,
            None => Said::none(),
        }
    }

    pub fn chores(&self) -> Vec<Chore> {
        std::mem::take(&mut locked(&self.chores))
    }

    fn leave(&self, chore: Chore) {
        let mut chores = locked(&self.chores);
        if !chores.contains(&chore) {
            chores.push(chore);
        }
        drop(chores);
        self.wake.notify_one();
    }

    fn last(&self, folder: &str, question: &Question) -> Option<(Said, Instant)> {
        let seen = locked(&self.seen);
        let seen = seen.get(folder).filter(|seen| seen.question == *question)?;
        Some((seen.said.clone(), seen.at))
    }

    async fn answer(&self, folder: &str, question: Question, need: Need) -> Said {
        let turn = {
            let mut turns = locked(&self.turns);
            turns.retain(|_, turn| Arc::strong_count(turn) > 1);
            Arc::clone(turns.entry(folder.to_owned()).or_default())
        };
        let _turn = turn.lock().await;
        let before = {
            let seen = locked(&self.seen);
            let seen = seen.get(folder).filter(|seen| seen.question == question);
            seen.map(|seen| (seen.said.clone(), seen.last_good.clone()))
        };
        let (before, last_good) = before.unzip();
        if need == Need::Any
            && let Some(said) = before.as_ref().filter(|said| said.is_answer())
        {
            return said.clone();
        }
        let last_good = last_good.flatten();
        let is_certain = need == Need::Certain;
        let mut said = self.read(folder, &question, is_certain).await;
        // A host that is away for a moment takes no pull request from the user's eyes. As in Paseo, only somebody who
        // asks in any case hears of it.
        if let Some(good) = last_good.as_ref().filter(|_| !is_certain)
            && said.error.is_some()
            && said.access == Access::SignedIn
        {
            said = good.clone();
        }
        if let (Some(before), Some(_), None) = (&before, &said.error, &said.pull_request)
            && before.host == said.host
        {
            said.pull_request.clone_from(&before.pull_request);
        }
        self.remember(folder, question, said.clone(), last_good);
        said
    }

    fn remember(&self, folder: &str, question: Question, said: Said, last_good: Option<Said>) {
        let is_new = {
            let mut seen = locked(&self.seen);
            seen.retain(|_, seen| seen.at.elapsed() < KEPT);
            let now = Seen {
                question: question.clone(),
                last_good: said.is_answer().then(|| said.clone()).or(last_good),
                said: said.clone(),
                at: Instant::now(),
            };
            let before = seen.insert(folder.to_owned(), now);
            before.is_none_or(|before| before.question != question || before.said != said)
        };
        if is_new {
            self.leave(Chore::Tell(folder.to_owned()));
        }
        self.want_origin(folder, &question);
    }

    async fn read(&self, folder: &str, question: &Question, again: bool) -> Said {
        let Some(address) = Address::read(&question.remote) else {
            return Said::none();
        };
        let Some(host) = self.github_at(&address).await else {
            // Signing in there with `gh` can make it a host that we know.
            return Said::only(Some(&address.host), Access::SignedOut);
        };
        let place = place(folder, &address, host);
        let kind = Some(GITHUB);
        let failed = |access, failure: &Failure| Said {
            error: Some(failure.to_string()),
            ..Said::only(kind, access)
        };
        if let Err(failure) = self.github.sign_in(&place, again).await {
            return match no_access(&failure) {
                Some(access) => Said::only(kind, access),
                None => failed(Access::Failed, &failure),
            };
        }
        let Some(search) = &question.search else {
            return Said::only(
                kind,
                match question.is_made_by_paseo {
                    true => Access::SignedIn,
                    false => Access::NoRemote,
                },
            );
        };
        match self.github.pull_request(&place, search).await {
            Ok(pull_request) => Said {
                pull_request,
                ..Said::only(kind, Access::SignedIn)
            },
            Err(failure) => match no_access(&failure) {
                Some(access) => Said::only(kind, access),
                None => failed(Access::SignedIn, &failure),
            },
        }
    }

    /// The host of an address, if it has a GitHub.
    async fn github_at(&self, address: &Address) -> Option<String> {
        if is_github(&address.host) {
            return Some(address.host.clone());
        }
        let host = match address.transport {
            Transport::Web => address.host.clone(),
            Transport::Ssh => self.meant_by(&address.host).await,
        };
        if is_github(&host) {
            return Some(host);
        }
        let known = locked(&self.hosts).get(&host).copied();
        let is_one = match known {
            Some((is_one, at)) if is_one || at.elapsed() < UNKNOWN => is_one,
            _ => {
                // A question that fails is asked again later, too.
                let is_one = self.github.is_on(&host).await.unwrap_or(false);
                locked(&self.hosts).insert(host.clone(), (is_one, Instant::now()));
                is_one
            }
        };
        is_one.then_some(host)
    }

    async fn meant_by(&self, name: &str) -> String {
        let known = locked(&self.names).get(name).cloned();
        if let Some(host) = known {
            return host;
        }
        let host = ssh::host_of(name).await.unwrap_or_else(|| name.to_owned());
        locked(&self.names).insert(name.to_owned(), host.clone());
        host
    }
}

fn place(folder: &str, address: &Address, host: String) -> github::Place {
    github::Place {
        folder: folder.to_owned(),
        host: Some(host).filter(|host| !is_github(host)),
        origin: address.repository(),
    }
}

/// Why the user cannot ask, if that is something that only they can change.
fn no_access(failure: &Failure) -> Option<Access> {
    match failure {
        Failure::NotInstalled => Some(Access::NoProgram),
        Failure::SignedOut { .. } => Some(Access::SignedOut),
        _ => None,
    }
}

fn locked<T>(map: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is a single step, so the maps are whole after a panic.
    map.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(remote: Option<&str>, commit: &str) -> Report {
        Report {
            is_ours: false,
            main: None,
            root: "/repo".into(),
            main_root: None,
            below_root: None,
            branch: Some("work".into()),
            dirty: false,
            remote: remote.map(str::to_owned),
            base: None,
            apart: None,
            upstream: paseo_core::git::Upstream::None,
            pull_remote: None,
            push_remote: None,
            search: Some(Search {
                branch: "work".into(),
                owner: None,
                commit: Some(commit.into()),
                local: "work".into(),
            }),
            is_made_by_paseo: false,
        }
    }

    #[tokio::test]
    async fn an_answer_only_counts_for_the_commit_that_it_was_about() {
        let hosts = CodeHosts::default();
        assert_eq!(hosts.known("/repo", &report(None, "a")), Some(Said::none()));
        // Nobody is asked about a repository that is in another folder.
        let first = report(Some("/elsewhere.git"), "a");
        assert_eq!(hosts.known("/repo", &first), None);
        assert_eq!(hosts.ask("/repo", &first).await, Said::none());
        assert_eq!(hosts.known("/repo", &first), Some(Said::none()));
        let second = report(Some("/elsewhere.git"), "b");
        assert_eq!(hosts.known("/repo", &second), None);
        assert_eq!(hosts.chores(), [Chore::Tell("/repo".into())]);
        assert_eq!(hosts.chores(), []);
    }
}
