//! What the host of a repository says about its change request.

use paseo_client::checkouts::{ForgeAccess, PullRequestStatus};
use paseo_protocol::CheckoutPrStatusMergeable;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Forge, Method, SignIn};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hosting {
    pub forge: Forge,
    /// Somebody is signed in there.
    pub is_connected: bool,
    pub sign_in: SignIn,
    /// Why it doesn't know the change request.
    pub problem: Option<String>,
    pub request: Option<Request>,
}

/// Before the daemon answered.
impl Default for Hosting {
    fn default() -> Self {
        Self {
            forge: Forge::default(),
            is_connected: true,
            sign_in: SignIn::NothingToDo,
            problem: None,
            request: None,
        }
    }
}

/// What GitLab calls a merge request, and the others a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    pub state: RequestState,
    pub is_draft: bool,
    pub is_merged: bool,
    pub mergeable: Mergeable,
    /// None if the host doesn't tell.
    pub merging: Option<Merging>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestState {
    Open,
    Closed,
    Merged,
    Other,
}

/// What people call it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Open,
    Merged,
    Closed,
}

impl Request {
    /// Its number, which is only in its address.
    pub fn number(&self) -> Option<u64> {
        let (_, rest) = self.url.split_once("://")?;
        let path = rest.split(['?', '#']).next()?;
        let parts: Vec<_> = path.split('/').skip(1).collect();
        parts.windows(2).find_map(|pair| {
            let is_number =
                !pair[1].is_empty() && pair[1].bytes().all(|byte| byte.is_ascii_digit());
            (matches!(pair[0], "pull" | "pulls" | "merge_requests") && is_number)
                .then(|| pair[1].parse().ok())?
        })
    }

    pub const fn outcome(&self) -> Outcome {
        match self.state {
            _ if self.is_merged => Outcome::Merged,
            RequestState::Merged => Outcome::Merged,
            RequestState::Open => Outcome::Open,
            RequestState::Closed | RequestState::Other => Outcome::Closed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mergeable {
    Yes,
    Conflicts,
    Unknown,
}

/// How a change request can be merged on its host.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Merging {
    pub is_ready: bool,
    pub can_enable_auto: bool,
    pub is_auto: bool,
    pub can_disable_auto: bool,
    /// Only a merge queue can merge it.
    pub is_queued: bool,
    pub methods: Vec<Method>,
    pub preferred: Option<Method>,
}

impl From<&PullRequestStatus> for Hosting {
    fn from(told: &PullRequestStatus) -> Self {
        let request = told
            .pull_request
            .as_ref()
            .filter(|told| !told.url.is_empty());
        let request = request.map(|told| {
            let older = || {
                let mut facts = serde_json::to_value(told.github.as_ref()?).ok()?;
                facts["forge"] = json!("github");
                Merging::read(&facts)
            };
            let facts = told
                .forge_specific
                .as_ref()
                .filter(|facts| !facts.is_null());
            Request {
                url: told.url.clone(),
                state: match told.state.as_str() {
                    "open" => RequestState::Open,
                    "closed" => RequestState::Closed,
                    "merged" => RequestState::Merged,
                    _ => RequestState::Other,
                },
                is_draft: told.is_draft == Some(true),
                is_merged: told.is_merged,
                mergeable: match told.mergeable {
                    Some(CheckoutPrStatusMergeable::MERGEABLE) => Mergeable::Yes,
                    Some(CheckoutPrStatusMergeable::CONFLICTING) => Mergeable::Conflicts,
                    Some(CheckoutPrStatusMergeable::UNKNOWN) | None => Mergeable::Unknown,
                },
                merging: facts.map_or_else(older, Merging::read),
            }
        });
        Self {
            forge: Forge::new(told.forge.as_deref()),
            is_connected: told.has_forge_features,
            sign_in: match told.access {
                ForgeAccess::NoProgram => SignIn::ProgramMissing,
                ForgeAccess::Unauthenticated => SignIn::Missing,
                _ => SignIn::NothingToDo,
            },
            problem: told.error.as_ref().map(|error| error.message.clone()),
            request,
        }
    }
}

/// What each kind of host tells. The daemon passes it on as it is.
#[derive(Deserialize)]
#[serde(tag = "forge", rename_all = "lowercase")]
enum Facts {
    GitHub(GitHub),
    GitLab(GitLab),
    Gitea(Gitea),
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct GitHub {
    merge_state_status: Option<String>,
    auto_merge_request: Option<serde_json::Map<String, Value>>,
    viewer_can_enable_auto_merge: bool,
    viewer_can_disable_auto_merge: bool,
    repository: Policy,
    is_merge_queue_enabled: bool,
    is_in_merge_queue: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Policy {
    auto_merge_allowed: bool,
    merge_commit_allowed: bool,
    squash_merge_allowed: bool,
    rebase_merge_allowed: bool,
    viewer_default_merge_method: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct GitLab {
    detailed_merge_status: Option<String>,
    merge_status: Option<String>,
    has_conflicts: bool,
    pipeline_status: Option<String>,
    merge_when_pipeline_succeeds: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Gitea {
    mergeable: bool,
    has_merged: bool,
}

const RUNNING_PIPELINE: [&str; 7] = [
    "created",
    "waiting_for_resource",
    "preparing",
    "pending",
    "running",
    "canceling",
    "scheduled",
];

impl Merging {
    /// None if the host is unknown or tells something else than expected.
    fn read(facts: &Value) -> Option<Self> {
        Some(match Facts::deserialize(facts).ok()? {
            Facts::GitHub(told) => told.merging(),
            Facts::GitLab(told) => told.merging(),
            Facts::Gitea(told) => Self {
                is_ready: told.mergeable && !told.has_merged,
                methods: Method::ALL.to_vec(),
                ..Self::default()
            },
        })
    }
}

impl GitHub {
    fn merging(self) -> Merging {
        let state = self.merge_state_status.as_deref();
        let policy = self.repository;
        let allowed = [
            (Method::Squash, policy.squash_merge_allowed),
            (Method::Merge, policy.merge_commit_allowed),
            (Method::Rebase, policy.rebase_merge_allowed),
        ];
        let allowed = allowed.into_iter().filter(|(_, is_allowed)| *is_allowed);
        Merging {
            is_ready: matches!(state, Some("CLEAN" | "HAS_HOOKS")),
            can_enable_auto: state == Some("BLOCKED")
                && policy.auto_merge_allowed
                && self.viewer_can_enable_auto_merge,
            is_auto: self.auto_merge_request.is_some(),
            can_disable_auto: self.viewer_can_disable_auto_merge,
            is_queued: self.is_merge_queue_enabled || self.is_in_merge_queue,
            methods: allowed.map(|(method, _)| method).collect(),
            preferred: match policy.viewer_default_merge_method.as_deref() {
                Some("SQUASH") => Some(Method::Squash),
                Some("MERGE") => Some(Method::Merge),
                Some("REBASE") => Some(Method::Rebase),
                _ => None,
            },
        }
    }
}

impl GitLab {
    fn merging(self) -> Merging {
        let is_auto = self.merge_when_pipeline_succeeds;
        let pipeline = self.pipeline_status.as_deref();
        Merging {
            is_ready: match self.detailed_merge_status.as_deref() {
                Some(status) => status == "mergeable",
                // GitLab before 15.6.
                None => {
                    self.merge_status.as_deref() == Some("can_be_merged") && !self.has_conflicts
                }
            },
            can_enable_auto: !is_auto
                && pipeline.is_some_and(|status| RUNNING_PIPELINE.contains(&status)),
            is_auto,
            can_disable_auto: is_auto,
            is_queued: false,
            methods: Method::ALL.to_vec(),
            preferred: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_number_is_in_its_address() {
        let number = |url: &str| {
            let request = Request {
                url: url.into(),
                state: RequestState::Open,
                is_draft: false,
                is_merged: false,
                mergeable: Mergeable::Unknown,
                merging: None,
            };
            request.number()
        };
        assert_eq!(number("https://github.com/a/b/pull/12"), Some(12));
        assert_eq!(number("https://a.example/a/b/pulls/3/files"), Some(3));
        assert_eq!(
            number("https://a.example/a/-/merge_requests/7?x=1"),
            Some(7)
        );
        assert_eq!(number("https://a.example/pull/b/pull/9"), Some(9));
        assert_eq!(number("https://a.example/a/b/issues/3"), None);
        assert_eq!(number("https://a.example/pull/3a"), None);
    }
}
