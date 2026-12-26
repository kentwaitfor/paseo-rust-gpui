//! Asks Gitea and its relatives through the user's own `tea`. It handles the sign-in, and its tokens stay with it.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use jiff::Timestamp;
use paseo_core::git::Offered;
use paseo_core::pull_requests::{
    Access, Action, Allowed, CheckDetails, NewRequest, NoTimeline, PullRequest, Search, Timeline,
};
use paseo_core::remotes::{Address, HostKind, ProjectPath, Repository};
use paseo_core::tickets::{Kind, Ticket};
use serde::de::DeserializeOwned;

use super::host_program::{HostProgram, opened, says_any};
use super::kept::Kept;
use super::program::Launch;
use super::response::{self, Response};
use crate::code_hosts::{AskedCheck, CodeHost, Failure, Opened, Place, Tool, Watching};

mod checks;
mod finding;
mod logins;
mod offered;
mod reading;
mod tickets;
mod watching;
mod writing;

use logins::login_for;
use reading::RepositoryView;

const TOOL: Tool = Tool {
    brand: "Gitea",
    name: "tea",
};
const LOGINS: [&str; 4] = ["login", "list", "-o", "json"];
/// For questions that only find out what a host is.
const SHORT: Duration = Duration::from_secs(10);
const SHORTER: Duration = Duration::from_secs(5);
/// Many worktrees of a repository ask for the same lists at about the same time.
const SHARED: Duration = Duration::from_secs(15);
/// Clients ask for the details of a running check again and again.
const NEWEST_COMMIT: Duration = Duration::from_secs(30);

pub struct Gitea {
    program: HostProgram,
    /// Which hosts asked us to wait, and until when.
    pauses: Mutex<HashMap<String, Timestamp>>,
    /// Answers about a repository, by the part of the address that was asked for.
    lists: Kept<(Address, String), String>,
    /// The newest commits of pull requests, by folder.
    commits: Kept<(String, Of), String>,
    watched: watching::Watched,
}

/// Which pull request is meant.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Of {
    Number(u64),
    Branch(String),
}

/// How to ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Manner {
    /// For something that the user just wanted.
    Plain,
    /// For what is asked again and again. It listens if the host is too busy.
    Regular,
    /// The same for whoever asks for it soon.
    Shared,
}

impl Default for Gitea {
    fn default() -> Self {
        Self {
            program: HostProgram {
                tool: TOOL,
                launch: Launch::new("tea", None, Default::default()),
                env: &[("GIT_TERMINAL_PROMPT", "0")],
                is_about_the_sign_in,
                secrets: &["--title", "--description", "--body"],
            },
            pauses: Mutex::default(),
            lists: Kept::lasting(SHARED),
            commits: Kept::lasting(NEWEST_COMMIT),
            watched: Default::default(),
        }
    }
}

impl Gitea {
    async fn run(&self, place: &Place, args: &[&str]) -> Result<String, Failure> {
        self.program.call(args).within(&place.folder).run().await
    }

    /// Asks Gitea for something at this address.
    async fn get<T: DeserializeOwned>(
        &self,
        place: &Place,
        manner: Manner,
        path: &str,
    ) -> Result<T, Failure> {
        self.program
            .read(&self.fetch(place, manner, path).await?, "")
    }

    /// The same for a list. No answer at all is an empty one.
    async fn list<T: DeserializeOwned>(
        &self,
        place: &Place,
        manner: Manner,
        path: &str,
    ) -> Result<Vec<T>, Failure> {
        self.program
            .read(&self.fetch(place, manner, path).await?, "[]")
    }

    async fn fetch(&self, place: &Place, manner: Manner, path: &str) -> Result<String, Failure> {
        let Some(origin) = place.origin.as_ref().filter(|_| manner != Manner::Plain) else {
            return self.run(place, &["api", path]).await;
        };
        self.is_free(&origin.host)?;
        let ask = async || self.fetch_carefully(place, &origin.host, path).await;
        match manner {
            Manner::Shared => {
                let key = (origin.clone(), path.to_owned());
                self.lists.get(key, ask).await
            }
            Manner::Plain | Manner::Regular => ask().await,
        }
    }

    /// `tea` also succeeds if the host has only an error to say, so this looks at the headers of the answer.
    async fn fetch_carefully(
        &self,
        place: &Place,
        host: &str,
        path: &str,
    ) -> Result<String, Failure> {
        let args = ["api", "-i", path];
        let ran = self.program.call(&args).within(&place.folder);
        let response = match ran.run_whole().await {
            Ok(printed) => Response::read(&printed.answer, &printed.said),
            Err(failure) => {
                if let Failure::Refused { said, printed, .. } = &failure {
                    let response = Response::read(printed, said);
                    let is_busy = says_any(said, &["too many requests"]);
                    if is_busy || response.status == Some(429) {
                        return Err(self.leave_alone(host, &response));
                    }
                }
                return Err(failure);
            }
        };
        match response.status {
            Some(429) => return Err(self.leave_alone(host, &response)),
            Some(status) if !(200..300).contains(&status) => {
                let said = format!("Gitea API returned HTTP {status}");
                return Err(self.program.refused(&args, &said, ""));
            }
            _ => {}
        }
        self.is_free(host)?;
        Ok(response.body)
    }

    /// Fails while a host wants to be left alone.
    fn is_free(&self, host: &str) -> Result<(), Failure> {
        let mut pauses = self.pauses();
        let now = Timestamp::now();
        pauses.retain(|_, until| *until > now);
        match pauses.get(host) {
            Some(&until) => Err(busy(host, until)),
            None => Ok(()),
        }
    }

    fn leave_alone(&self, host: &str, response: &Response) -> Failure {
        let until = response.free_again(Timestamp::now());
        let mut pauses = self.pauses();
        let known = pauses.entry(host.to_owned()).or_insert(until);
        *known = until.max(*known);
        busy(host, *known)
    }

    fn pauses(&self) -> MutexGuard<'_, HashMap<String, Timestamp>> {
        // Every change is a single step, so the map is whole after a panic.
        self.pauses.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gitea or Forgejo, if the user signed in on this host.
    async fn recognize(&self, host: &str) -> Option<HostKind> {
        let logins = self.program.call(&LOGINS).limit(SHORT).run().await.ok()?;
        let login = login_for(&logins, host)?;
        // Only Forgejo has this address.
        let args = ["api", "--login", &login, "-i", "/api/forgejo/v1/version"];
        let answer = self.program.call(&args).limit(SHORTER).run_whole().await;
        let is_forgejo = answer.is_ok_and(|printed| {
            let status = response::status_in(&printed.said);
            let status = status.or_else(|| response::status_in(&printed.answer));
            status.is_some_and(|status| (200..300).contains(&status))
        });
        Some(match is_forgejo {
            true => HostKind::Forgejo,
            false => HostKind::Gitea,
        })
    }

    async fn open(&self, place: &Place, new: &NewRequest) -> Result<Opened, Failure> {
        let args = [
            "pr",
            "create",
            "--title",
            &new.title,
            "--description",
            &new.body,
            "--head",
            &new.head,
            "--base",
            &new.base,
        ];
        let printed = self.run(place, &args).await?;
        let nothing = "tea reported a created pull request but returned no URL";
        opened(&printed, "/pulls/").ok_or_else(|| self.program.refused(&args, nothing, ""))
    }

    async fn act(&self, place: &Place, allowed: Allowed) -> Result<(), Failure> {
        let number = allowed.number().to_string();
        let method = match allowed.action() {
            Action::Merge(method) => method.to_string(),
            Action::MergeWhenReady(_) | Action::DoNotMerge => {
                return Err(Failure::Useless("Gitea cannot merge later".into()));
            }
        };
        let args = ["pr", "merge", &number, "--style", &method];
        self.run(place, &args).await.map(drop)
    }
}

impl CodeHost for Gitea {
    fn recognize<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Option<HostKind>> {
        self.recognize(host).boxed()
    }

    fn prepare<'a>(&'a self, place: &'a Place, again: bool) -> BoxFuture<'a, Result<(), Failure>> {
        if again {
            let is_here = |(origin, _): &(Address, String)| Some(origin) == place.origin.as_ref();
            self.lists.forget(is_here);
        }
        async { Ok(()) }.boxed()
    }

    /// `tea` does not say what is wrong, so Paseo does not tell it either.
    fn sign_in<'a>(&'a self, place: &'a Place) -> BoxFuture<'a, Result<(), Option<Access>>> {
        async {
            let origin = place.origin.as_ref().ok_or(None)?;
            let logins = self.run(place, &LOGINS).await.map_err(|_| None)?;
            login_for(&logins, &origin.host).map(drop).ok_or(None)
        }
        .boxed()
    }

    fn pull_request<'a>(
        &'a self,
        place: &'a Place,
        search: &'a Search,
    ) -> BoxFuture<'a, Result<Option<PullRequest>, Failure>> {
        self.find(place, search).boxed()
    }

    fn parent<'a>(
        &'a self,
        place: &'a Place,
    ) -> BoxFuture<'a, Result<Option<ProjectPath>, Failure>> {
        async {
            let Some(repository) = place.repository() else {
                return Ok(None);
            };
            let path = path_of(Some(&repository));
            let view: RepositoryView = self.get(place, Manner::Plain, &path).await?;
            Ok(view.parent())
        }
        .boxed()
    }

    fn open<'a>(
        &'a self,
        place: &'a Place,
        new: &'a NewRequest,
    ) -> BoxFuture<'a, Result<Opened, Failure>> {
        self.open(place, new).boxed()
    }

    fn act<'a>(&'a self, place: &'a Place, allowed: Allowed) -> BoxFuture<'a, Result<(), Failure>> {
        self.act(place, allowed).boxed()
    }

    fn offered<'a>(
        &'a self,
        place: &'a Place,
        number: u64,
        _: &'a [(String, String)],
    ) -> BoxFuture<'a, Result<Offered, Failure>> {
        self.offered(place, number).boxed()
    }

    fn timeline<'a>(
        &'a self,
        place: &'a Place,
        repository: &'a Repository,
        number: u64,
    ) -> BoxFuture<'a, Result<Timeline, NoTimeline>> {
        self.timeline(place, repository, number).boxed()
    }

    fn check<'a>(
        &'a self,
        place: &'a Place,
        asked: &'a AskedCheck,
    ) -> BoxFuture<'a, Result<CheckDetails, Failure>> {
        self.check(place, asked).boxed()
    }

    fn tickets<'a>(
        &'a self,
        place: &'a Place,
        kind: Kind,
        asked: &'a str,
        most: Option<i64>,
    ) -> BoxFuture<'a, Result<Vec<Ticket>, Failure>> {
        self.tickets(place, kind, asked, most).boxed()
    }

    fn watching(&self) -> Option<&dyn Watching> {
        Some(self)
    }

    fn forget(&self, folder: &str) {
        self.commits.forget(|(one, _)| one == folder);
    }
}

/// The address of a repository in Gitea. `tea` can find out itself which one a folder has.
fn path_of(repository: Option<&Repository>) -> String {
    match repository {
        Some(repository) => format!("repos/{}", repository.encoded()),
        None => "repos/{owner}/{repo}".into(),
    }
}

fn busy(host: &str, until: Timestamp) -> Failure {
    Failure::Busy {
        host: host.to_owned(),
        until,
    }
}

fn is_about_the_sign_in(text: &str) -> bool {
    says_any(
        text,
        &[
            "401",
            "unauthorized",
            "not logged in",
            "authentication failed",
            "no token",
            "invalid token",
            "no login",
            "no logins",
        ],
    )
}
