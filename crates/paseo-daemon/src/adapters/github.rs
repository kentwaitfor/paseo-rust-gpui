//! Asks GitHub through the user's own `gh`. It handles the sign-in, and its tokens stay with it.

use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use paseo_core::git::Offered;
use paseo_core::pull_requests::{
    Access, Allowed, CheckDetails, NewRequest, NoTimeline, PullRequest, Search, Timeline,
};
use paseo_core::remotes::{HostKind, ProjectPath, Repository};
use paseo_core::tickets::{Kind, Ticket, query};

use super::host_program::{Call, HostProgram};
use super::program::Launch;
use crate::code_hosts::{
    Answers, AskedCheck, CodeHost, Failure, Opened, Place, SearchRules, Tool, Wanted, Watching,
};

mod acting;
mod batch;
mod checks;
mod finding;
mod offered;
mod pictures;
mod reading;
mod repositories;
mod tickets;
mod watching;
mod writing;

use super::kept::Kept;
pub use repositories::Hosted;

const TOOL: Tool = Tool {
    brand: "GitHub",
    name: "gh",
};

/// How long a sign-in counts without asking again.
const FRESH: Duration = Duration::from_secs(30);
/// How many results a search has if nobody says it.
const USUAL: i64 = 20;
/// `gh` fails if it wants to know something, and does not try to ask.
const NO_QUESTIONS: (&str, &str) = ("GH_PROMPT_DISABLED", "1");
/// For a question that only finds out what a host is.
const SHORT: Duration = Duration::from_secs(10);

pub struct GitHub {
    program: HostProgram,
    /// When the sign-in on a host was last seen to work.
    signed_in: Mutex<HashMap<String, Instant>>,
    memory: batch::Memory,
    /// The hosts of companies where the sign-in is known to work without the user's variables.
    watched_hosts: Mutex<HashSet<String>>,
    logs: checks::Logs,
    // As in Paseo, these count for a while. The first part is the folder.
    timelines: Kept<(String, u64), Result<Timeline, NoTimeline>>,
    checks: Kept<(String, checks::Asked), CheckDetails>,
    offers: Kept<(String, u64), Offered>,
    searches: Kept<(String, Kind, String, i64), Vec<Ticket>>,
}

impl Default for GitHub {
    fn default() -> Self {
        Self::new(Launch::new("gh", None, Default::default()))
    }
}

impl GitHub {
    pub fn new(program: Launch) -> Self {
        let program = HostProgram {
            tool: TOOL,
            launch: program,
            env: &[("GIT_TERMINAL_PROMPT", "0")],
            is_about_the_sign_in,
            secrets: &[],
        };
        Self {
            program,
            signed_in: Mutex::default(),
            memory: batch::Memory::default(),
            watched_hosts: Mutex::default(),
            logs: checks::Logs::default(),
            timelines: Kept::lasting(FRESH),
            checks: Kept::lasting(FRESH),
            offers: Kept::lasting(FRESH),
            searches: Kept::lasting(FRESH),
        }
    }

    async fn run(&self, place: &Place, args: &[&str]) -> Result<String, Failure> {
        self.call(place, args).run().await
    }

    fn call<'a>(&'a self, place: &'a Place, args: &[&str]) -> Call<'a> {
        let call = self.program.call(args).within(&place.folder);
        // Without this, some commands go to github.com, whatever the repository is.
        match &place.host {
            Some(host) => call.with("GH_HOST", host),
            None => call,
        }
    }

    /// Fails if the user is not signed in on the host. `again` asks also if that was seen a moment ago.
    pub async fn sign_in(&self, place: &Place, again: bool) -> Result<(), Failure> {
        let host = place.host.as_deref().unwrap_or("github.com");
        let seen = || {
            // Every change is a single step, so the map is whole after a panic.
            let seen = self.signed_in.lock();
            seen.unwrap_or_else(PoisonError::into_inner)
        };
        let is_fresh = |at: &Instant| at.elapsed() < FRESH;
        if !again && seen().get(host).is_some_and(is_fresh) {
            return Ok(());
        }
        match self.run(place, &user(host)).await {
            Ok(_) => {
                seen().insert(host.to_owned(), Instant::now());
                Ok(())
            }
            Err(failure) => {
                seen().remove(host);
                Err(failure)
            }
        }
    }

    /// Whether a host has a GitHub on which the user is signed in.
    pub async fn is_on(&self, host: &str) -> Result<bool, Failure> {
        let ask = |args: &[&str]| {
            let call = self.program.call(args).quietly().limit(SHORT);
            call.with(NO_QUESTIONS.0, NO_QUESTIONS.1).run()
        };
        let is_unclear =
            || Failure::Useless(format!("Unable to verify GitHub Enterprise host {host}"));
        // Without a sign-in, `gh` would ask any host, and one that answers everything would look like GitHub.
        match ask(&["auth", "token", "--hostname", host]).await {
            Ok(_) => {}
            Err(Failure::Refused { said, .. }) => {
                let said = said.to_lowercase();
                if said.contains("no oauth token") {
                    return Ok(false);
                }
                // An old `gh` cannot say it. Then only the question below can tell.
                let is_old = said.contains("unknown command") || said.contains("unknown flag");
                if !is_old {
                    return Err(is_unclear());
                }
            }
            Err(Failure::NotInstalled(tool)) => return Err(Failure::NotInstalled(tool)),
            Err(_) => return Err(is_unclear()),
        }
        match ask(&user(host)).await {
            Ok(_) => Ok(true),
            Err(Failure::SignedOut { .. }) => Ok(false),
            Err(Failure::NotInstalled(tool)) => Err(Failure::NotInstalled(tool)),
            Err(_) => Err(is_unclear()),
        }
    }
}

impl CodeHost for GitHub {
    fn recognize<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Option<HostKind>> {
        // A question that fails is asked again later, too.
        async {
            let is_on = self.is_on(host).await.unwrap_or(false);
            is_on.then_some(HostKind::GitHub)
        }
        .boxed()
    }

    fn prepare<'a>(&'a self, place: &'a Place, again: bool) -> BoxFuture<'a, Result<(), Failure>> {
        self.sign_in(place, again).boxed()
    }

    fn sign_in<'a>(&'a self, place: &'a Place) -> BoxFuture<'a, Result<(), Option<Access>>> {
        // As in Paseo, every other failure counts as a sign-in that is missing.
        let reason = |failure: Failure| Some(failure.no_access().unwrap_or(Access::SignedOut));
        async move { self.sign_in(place, false).await.map_err(reason) }.boxed()
    }

    fn pull_request<'a>(
        &'a self,
        place: &'a Place,
        search: &'a Search,
    ) -> BoxFuture<'a, Result<Option<PullRequest>, Failure>> {
        self.pull_request(place, search).boxed()
    }

    fn pull_requests<'a>(&'a self, wanted: &'a [Wanted]) -> BoxFuture<'a, Answers> {
        self.pull_requests(wanted).boxed()
    }

    fn parent<'a>(
        &'a self,
        place: &'a Place,
    ) -> BoxFuture<'a, Result<Option<ProjectPath>, Failure>> {
        async { Ok(self.parent(place).await?.map(ProjectPath::from)) }.boxed()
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
        remotes: &'a [(String, String)],
    ) -> BoxFuture<'a, Result<Offered, Failure>> {
        let ask = async move || self.offered(place, number, remotes).await;
        self.offers.get((place.folder.clone(), number), ask).boxed()
    }

    /// As in Paseo, that there is no answer counts for a while, too, and the repository makes no difference then.
    fn timeline<'a>(
        &'a self,
        place: &'a Place,
        repository: &'a Repository,
        number: u64,
    ) -> BoxFuture<'a, Result<Timeline, NoTimeline>> {
        let ask = async move || {
            let timeline = self.timeline(place, repository, number).await;
            Ok::<_, Infallible>(timeline)
        };
        async move {
            let key = (place.folder.clone(), number);
            let Ok(timeline) = self.timelines.get(key, ask).await;
            timeline
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        place: &'a Place,
        asked: &'a AskedCheck,
    ) -> BoxFuture<'a, Result<CheckDetails, Failure>> {
        async move {
            let asked = checks::Asked::read(asked)?;
            let ask = async || self.check(place, &asked).await;
            let key = (place.folder.clone(), asked.clone());
            self.checks.get(key, ask).await
        }
        .boxed()
    }

    fn tickets<'a>(
        &'a self,
        place: &'a Place,
        kind: Kind,
        asked: &'a str,
        most: Option<i64>,
    ) -> BoxFuture<'a, Result<Vec<Ticket>, Failure>> {
        async move {
            let query = query(asked, place.host.as_deref());
            let most = most.unwrap_or(USUAL);
            let ask = async || self.tickets(place, kind, query, most).await;
            let key = (place.folder.clone(), kind, query.to_owned(), most);
            self.searches.get(key, ask).await
        }
        .boxed()
    }

    fn watching(&self) -> Option<&dyn Watching> {
        Some(self)
    }

    fn search_rules(&self) -> SearchRules {
        SearchRules {
            can_be_incomplete: true,
            ..Default::default()
        }
    }

    fn forget(&self, folder: &str) {
        self.timelines.forget(|(one, _)| one == folder);
        self.checks.forget(|(one, _)| one == folder);
        self.offers.forget(|(one, _)| one == folder);
        self.searches.forget(|(one, ..)| one == folder);
    }
}

impl GitHub {
    /// The repository that this one was copied from, where its issues and pull requests are.
    pub async fn parent(&self, place: &Place) -> Result<Option<Repository>, Failure> {
        let Some(origin) = self.origin(place).await else {
            return Ok(None);
        };
        let view = self.view_of(place, &origin).await?;
        Ok(view.parent())
    }
}

/// Uses the sign-in, as the commands do that come after it.
fn user(host: &str) -> [&str; 5] {
    ["api", "--hostname", host, "--silent", "user"]
}

fn is_about_the_sign_in(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        "gh auth login",
        "not logged into any github hosts",
        "authentication failed",
        "authentication required",
        "bad credentials",
        "http 401",
    ]
    .iter()
    .any(|words| text.contains(words))
}

fn is_about_the_limit(failure: &Failure) -> bool {
    let Failure::Refused { said, .. } = failure else {
        return false;
    };
    let said = said.to_lowercase();
    let is_named = said.contains("rate limit") || said.contains("rate_limit");
    is_named && (said.contains("exceed") || said.contains("exhaust"))
}

/// Milliseconds since 1970.
fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

#[cfg(test)]
mod tests;
