//! The pull request itself.

use std::fmt;

use paseo_git_actions::Forge;
use paseo_protocol::{
    CheckoutPrStatus as Told, PullRequestTimelineResponsePayloadItemsItem as ToldMessage,
};
use serde_json::Value;

use crate::check::{Check, CheckStatus, Kind, Runs};
use crate::gitlab::{Approvals, Facts, Pipeline};
use crate::message::Message;

/// The number of a pull request on its host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Number(pub u64);

impl fmt::Display for Number {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(to)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PullRequest {
    pub forge: Forge,
    pub number: Number,
    /// Who the repository belongs to, and its name.
    pub owner: Option<String>,
    pub repository: Option<String>,
    /// Both in one, on hosts where there can be more parts.
    pub project: Option<String>,
    pub title: String,
    pub state: RequestState,
    pub url: String,
    pub checks: Vec<Check>,
    pub approvals: Option<Approvals>,
    /// To show in place of the checks.
    pub pipeline: Option<Pipeline>,
    /// The oldest first.
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestState {
    Open,
    Draft,
    Merged,
    Closed,
}

impl RequestState {
    fn of(told: &Told) -> Self {
        match told.state.as_str() {
            _ if told.is_merged => Self::Merged,
            "merged" => Self::Merged,
            "open" if told.is_draft == Some(true) => Self::Draft,
            "open" => Self::Open,
            _ => Self::Closed,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Draft => "Draft",
            Self::Merged => "Merged",
            Self::Closed => "Closed",
        }
    }
}

impl PullRequest {
    /// `messages` are those of the same pull request, and `now` is in milliseconds. `None` if the
    /// daemon does not tell the number, as then there is nothing to ask for.
    pub fn read(forge: Forge, told: &Told, messages: &[ToldMessage], now: f64) -> Option<Self> {
        let number = Number(told.number.as_ref()?.0 as u64);
        let facts = told.forge_specific.as_ref();
        let checks = told.checks.as_deref().unwrap_or_default();
        let mut checks: Vec<_> = checks
            .iter()
            .map(|check| Check::read(check, &told.url))
            .collect();
        if checks.is_empty() {
            checks.extend(gitea_check(facts, &told.url));
        }
        let gitlab = Facts::read(facts);
        Some(Self {
            forge,
            number,
            owner: told.repo_owner.clone().filter(|text| !text.is_empty()),
            repository: told.repo_name.clone().filter(|text| !text.is_empty()),
            project: told.project_path.clone(),
            title: told.title.clone(),
            state: RequestState::of(told),
            url: told.url.clone(),
            checks,
            approvals: gitlab.as_ref().and_then(Facts::approvals),
            pipeline: gitlab.and_then(Facts::pipeline),
            messages: messages
                .iter()
                .filter_map(|told| Message::read(told, now))
                .collect(),
        })
    }

    /// The repository, as people write it.
    pub fn place(&self) -> Option<String> {
        self.project.clone().or_else(|| {
            let (owner, name) = self.owner.as_ref().zip(self.repository.as_ref())?;
            Some(format!("{owner}/{name}"))
        })
    }

    /// Such as "#12".
    pub fn sign(&self) -> String {
        format!("{}{}", self.forge.sign(), self.number)
    }
}

/// Gitea and those after it only tell how all checks went together.
fn gitea_check(facts: Option<&Value>, url: &str) -> Option<Check> {
    let facts = facts.filter(|facts| facts["forge"] == "gitea")?;
    let is_flag = |name: &str| facts.get(name).is_none_or(Value::is_boolean);
    let told = facts["ciStatus"].as_str().filter(|told| !told.is_empty())?;
    if !is_flag("mergeable") || !is_flag("hasMerged") {
        return None;
    }
    let status = match told.to_lowercase().as_str() {
        "success" => CheckStatus::Success,
        "failure" | "error" | "warning" => CheckStatus::Failure,
        "skipped" => CheckStatus::Skipped,
        _ => CheckStatus::Pending,
    };
    let traits: &[&str] = if told == "warning" { &["warning"] } else { &[] };
    Some(Check {
        name: "CI".into(),
        workflow: None,
        status,
        kind: Kind::new(status, traits.iter().copied()),
        timing: None,
        url: url.into(),
        runs: Runs::default(),
    })
}
