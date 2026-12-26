//! What every kind of code host can do. There is an adapter for each kind.

use std::collections::HashSet;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join_all};
use jiff::Timestamp;
use paseo_core::git::Offered;
use paseo_core::pull_requests::{
    Access, Allowed, CheckDetails, NewRequest, NoTimeline, PullRequest, Search, Timeline,
};
use paseo_core::remotes::{Address, HostKind, ProjectPath, Repository};
use paseo_core::tickets::{Kind, Ticket};
use paseo_core::watches::Snapshot;
use serde::Deserialize;
use serde_json::{Map, Value};

/// A repository on a code host, and the user's copy of it.
#[derive(Debug, Clone)]
pub struct Place {
    pub kind: HostKind,
    pub folder: String,
    /// Where a company has a code host of its own. `None` is the one for everybody.
    pub host: Option<String>,
    /// The address of `origin`.
    pub origin: Option<Address>,
}

impl Place {
    /// What `origin` names, if that is a repository as on GitHub.
    pub fn repository(&self) -> Option<Repository> {
        self.origin.as_ref()?.repository()
    }
}

/// The branch of a folder that can have a pull request.
#[derive(Debug, Clone)]
pub struct Wanted {
    pub place: Place,
    pub search: Search,
}

pub struct Answers {
    /// In the order of what was wanted.
    pub each: Vec<Result<Option<PullRequest>, Failure>>,
    /// The host should not be asked before this.
    pub pause: Option<Timestamp>,
}

/// A pull request that is there now.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Opened {
    #[serde(rename = "html_url")]
    pub url: String,
    pub number: u64,
}

/// Which check somebody asks about. Each kind of host needs something else.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AskedCheck {
    pub owner: Option<String>,
    pub name: Option<String>,
    pub run: Option<i64>,
    pub workflow_run: Option<i64>,
    pub pull_request: Option<i64>,
}

/// What Paseo does differently for some kinds of hosts when it searches them.
#[derive(Debug, Clone, Copy, Default)]
pub struct SearchRules {
    /// If only the issues or only the pull requests can be read, nobody hears of the others.
    pub can_be_incomplete: bool,
    /// Whoever searches for a number wants the ticket with this number first.
    pub number_first: bool,
}

/// A program that talks to a kind of code host, with the words for it in messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tool {
    pub brand: &'static str,
    pub name: &'static str,
}

/// Why a code host had no answer. The texts are Paseo's, because clients show them.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Failure {
    #[error("{} CLI ({}) is not installed or not in PATH", .0.brand, .0.name)]
    NotInstalled(Tool),
    #[error("{} CLI authentication failed", .tool.brand)]
    SignedOut {
        tool: Tool,
        /// What the program wrote about it.
        said: String,
    },
    #[error("{} CLI command failed: {} {command}", .tool.brand, .tool.name)]
    Refused {
        tool: Tool,
        command: String,
        /// What it wrote about the failure.
        said: String,
        /// What it printed in spite of it, such as the answers to other parts of the question.
        printed: String,
    },
    #[error("Could not read {} response: {why}", .tool.name)]
    Unreadable { tool: Tool, why: &'static str },
    /// There was an answer, but not one that helps.
    #[error("{0}")]
    Useless(String),
    /// The regular looks leave the rest of what the host allows to the user.
    #[error("GitHub GraphQL polling paused until {0}")]
    Paused(Timestamp),
    /// It asked us to wait.
    #[error("Change request polling for {host} is rate-limited until {until:.3}")]
    Busy { host: String, until: Timestamp },
}

impl Failure {
    /// What the program wrote about it, or else our own words.
    pub fn explanation(&self) -> String {
        match self {
            Self::SignedOut { said, .. } | Self::Refused { said, .. } if !said.is_empty() => {
                said.clone()
            }
            other => other.to_string(),
        }
    }

    /// Whether the host was asked, but there is no such thing or it may not be seen.
    pub fn is_about_the_question(&self) -> bool {
        matches!(self, Self::Refused { .. } | Self::Unreadable { .. })
    }

    /// Why the user cannot ask, if that is something that only they can change.
    pub fn no_access(&self) -> Option<Access> {
        match self {
            Self::NotInstalled(_) => Some(Access::NoProgram),
            Self::SignedOut { .. } => Some(Access::SignedOut),
            _ => None,
        }
    }

    /// `words` are in lower case.
    pub fn says(&self, words: &str) -> bool {
        matches!(self, Self::Refused { said, .. } if said.to_lowercase().contains(words))
    }
}

/// A pull request that agents watch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedRequest {
    /// As [`Watching::url`] returned it.
    pub url: String,
    /// When each thing that people did was last changed, by its id, as far as agents know of it.
    pub known: Map<String, Value>,
    /// The ids of everything that agents know of, also of what cannot change.
    pub seen: HashSet<String>,
}

/// How to go on with the looks at the pull requests on a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// One question is about all of them, so they are looked at together.
    Together,
    /// Each one has questions of its own. This many are looked at side by side.
    Apart(usize),
}

/// A time without questions, because the host allows only so many.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pause {
    pub until: Timestamp,
    pub why: String,
}

/// Looks at pull requests by their addresses, without a copy of the repository.
pub trait Watching: Send + Sync {
    /// The one way to write the address of a pull request. Fails if this is none.
    fn url(&self, address: &str) -> Result<String, String>;

    /// Its short name for people.
    fn describe(&self, url: &str) -> String;

    /// The host that is asked about a pull request. Pauses are for all that is on it.
    fn host(&self, url: &str) -> String;

    /// Whether a host should not be asked for a while.
    fn pause(&self, host: &str) -> Option<Pause>;

    fn pace(&self, host: &str) -> Pace;

    /// What they are like now, in the order in which they are asked for. All are on this host.
    fn look<'a>(
        &'a self,
        host: &'a str,
        asked: &'a [AskedRequest],
    ) -> BoxFuture<'a, Vec<Result<Snapshot, Failure>>>;
}

pub trait CodeHost: Send + Sync {
    /// What a host is, if this adapter knows it and the user signed in on it.
    fn recognize<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Option<HostKind>>;

    /// Fails if it is of no use to ask for a pull request. `again` finds out also if that was seen a moment ago.
    fn prepare<'a>(&'a self, _: &'a Place, _again: bool) -> BoxFuture<'a, Result<(), Failure>> {
        async { Ok(()) }.boxed()
    }

    /// Fails if the user is not signed in, with the reason if there is one to tell.
    fn sign_in<'a>(&'a self, place: &'a Place) -> BoxFuture<'a, Result<(), Option<Access>>>;

    /// `None` if the branch has none. On the main branch, only an open one counts.
    fn pull_request<'a>(
        &'a self,
        place: &'a Place,
        search: &'a Search,
    ) -> BoxFuture<'a, Result<Option<PullRequest>, Failure>>;

    /// The same for many on one host.
    fn pull_requests<'a>(&'a self, wanted: &'a [Wanted]) -> BoxFuture<'a, Answers> {
        async {
            let each = wanted
                .iter()
                .map(|wanted| self.pull_request(&wanted.place, &wanted.search));
            Answers {
                each: join_all(each).await,
                pause: None,
            }
        }
        .boxed()
    }

    /// The repository that this one was copied from, where its issues and pull requests are.
    fn parent<'a>(
        &'a self,
        place: &'a Place,
    ) -> BoxFuture<'a, Result<Option<ProjectPath>, Failure>>;

    /// Opens a pull request for a branch that is at `origin`.
    fn open<'a>(
        &'a self,
        place: &'a Place,
        new: &'a NewRequest,
    ) -> BoxFuture<'a, Result<Opened, Failure>>;

    fn act<'a>(&'a self, place: &'a Place, allowed: Allowed) -> BoxFuture<'a, Result<(), Failure>>;

    /// The branch of a pull request. `remotes` are those of the user's copy, with their addresses.
    fn offered<'a>(
        &'a self,
        place: &'a Place,
        number: u64,
        remotes: &'a [(String, String)],
    ) -> BoxFuture<'a, Result<Offered, Failure>>;

    /// What people wrote about a pull request. `repository` is what the client calls it.
    fn timeline<'a>(
        &'a self,
        place: &'a Place,
        repository: &'a Repository,
        number: u64,
    ) -> BoxFuture<'a, Result<Timeline, NoTimeline>>;

    fn check<'a>(
        &'a self,
        place: &'a Place,
        asked: &'a AskedCheck,
    ) -> BoxFuture<'a, Result<CheckDetails, Failure>>;

    /// Searches the issues or the pull requests of a repository.
    fn tickets<'a>(
        &'a self,
        place: &'a Place,
        kind: Kind,
        asked: &'a str,
        most: Option<i64>,
    ) -> BoxFuture<'a, Result<Vec<Ticket>, Failure>>;

    fn search_rules(&self) -> SearchRules {
        SearchRules::default()
    }

    /// `None` if agents cannot watch pull requests there.
    fn watching(&self) -> Option<&dyn Watching> {
        None
    }

    /// Something was done in a folder, so what is remembered about it is old.
    fn forget(&self, _folder: &str) {}
}
