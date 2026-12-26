//! The pull request of a workspace.

use paseo_protocol::{
    CreationSnapshotWorkspaceGithubRuntimePullRequest as Said,
    CreationSnapshotWorkspaceGithubRuntimePullRequestChecksItem as Check,
    CreationSnapshotWorkspaceGithubRuntimePullRequestChecksItemStatus as CheckStatus,
    CreationSnapshotWorkspaceGithubRuntimePullRequestChecksStatus as AllChecks,
};

/// A pull request, or what other places call it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRequest {
    pub url: String,
    pub number: u64,
    pub state: ChangeState,
    pub checks: Option<Checks>,
    /// How many checks there are of each kind. `None` if there are no checks.
    pub counts: Option<Vec<(CheckKind, usize)>>,
    /// The id that daemons have for the place where it is, such as `github`.
    pub forge: String,
    /// What GitLab calls it.
    pub is_merge_request: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeState {
    Open,
    Merged,
    Closed,
}

/// One failure is enough, also while others still run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    Passed,
    Failed,
    Running { done: usize, of: usize },
}

/// What a person has to know of a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckKind {
    Passed,
    Failed,
    Warning,
    /// Somebody has to do something before it goes on.
    ActionRequired,
    /// It starts when somebody wants it.
    Manual,
    Pending,
}

impl CheckKind {
    const ALL: [Self; 6] = [
        Self::Passed,
        Self::Failed,
        Self::Warning,
        Self::ActionRequired,
        Self::Manual,
        Self::Pending,
    ];

    /// `None` for one that did not run.
    fn of(check: &Check) -> Option<Self> {
        let has = |name| check.traits.iter().flatten().any(|own| own == name);
        Some(match check.status {
            _ if has("action_required") => Self::ActionRequired,
            _ if has("warning") => Self::Warning,
            _ if has("manual") => Self::Manual,
            CheckStatus::Success => Self::Passed,
            CheckStatus::Failure => Self::Failed,
            CheckStatus::Skipped | CheckStatus::Cancelled => return None,
            CheckStatus::Pending => Self::Pending,
        })
    }

    fn counts(said: &Said) -> Option<Vec<(Self, usize)>> {
        let checks = said.checks.as_deref().filter(|all| !all.is_empty())?;
        let count = |kind| {
            checks
                .iter()
                .filter(|own| Self::of(own) == Some(kind))
                .count()
        };
        let counts = Self::ALL.map(|kind| (kind, count(kind)));
        Some(counts.into_iter().filter(|(_, count)| *count > 0).collect())
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Passed => "Passed",
            Self::Failed => "Failed",
            Self::Warning => "Warnings",
            Self::ActionRequired => "Action required",
            Self::Manual => "Manual",
            Self::Pending => "Pending",
        }
    }
}

impl ChangeRequest {
    pub(crate) fn read(said: &Said, forge: Option<&str>) -> Option<Self> {
        let state = match &*said.state {
            _ if said.is_merged => ChangeState::Merged,
            "merged" => ChangeState::Merged,
            "open" => ChangeState::Open,
            _ => ChangeState::Closed,
        };
        let (kind, number) = place_in(&said.url)?;
        Some(Self {
            url: said.url.clone(),
            number,
            is_merge_request: kind == "merge_requests",
            state,
            checks: Checks::read(said),
            counts: CheckKind::counts(said),
            forge: forge
                .filter(|forge| !forge.is_empty())
                .unwrap_or("github")
                .into(),
        })
    }

    /// The page with its checks, if the place has one, and otherwise its own.
    pub fn checks_page(&self) -> String {
        let page = match &*self.forge {
            "github" => "checks",
            "gitlab" => "pipelines",
            _ => return self.url.clone(),
        };
        let end = self.url.find(['?', '#']).unwrap_or(self.url.len());
        let (path, rest) = self.url.split_at(end);
        format!("{}/{page}{rest}", path.strip_suffix('/').unwrap_or(path))
    }

    /// With the sign that people write before the number.
    pub fn label(&self) -> String {
        if self.is_merge_request {
            format!("Merge request !{}", self.number)
        } else {
            format!("Pull request #{}", self.number)
        }
    }
}

/// The word before the number, and the number. The original only trusts the address.
fn place_in(url: &str) -> Option<(&str, u64)> {
    let (_, place) = url.split_once("://")?;
    let path = place.split(['?', '#']).next()?;
    let mut parts = path.split('/').skip(1).peekable();
    while let Some(part) = parts.next() {
        let number = parts
            .peek()
            .filter(|next| !next.is_empty() && next.bytes().all(|digit| digit.is_ascii_digit()));
        if let ("pull" | "pulls" | "merge_requests", Some(number)) = (part, number) {
            return Some((part, number.parse().ok()?));
        }
    }
    None
}

impl Checks {
    fn read(said: &Said) -> Option<Self> {
        let checks = said.checks.as_deref().unwrap_or_default();
        if checks.is_empty() {
            return match said.checks_status? {
                AllChecks::None => None,
                AllChecks::Success => Some(Self::Passed),
                AllChecks::Failure => Some(Self::Failed),
                AllChecks::Pending => Some(Self::Running { done: 0, of: 1 }),
            };
        }
        if checks
            .iter()
            .any(|check| check.status == CheckStatus::Failure)
        {
            return Some(Self::Failed);
        }
        let is_done = |status| status != CheckStatus::Pending;
        let done = checks.iter().filter(|check| is_done(check.status)).count();
        let of = checks.len();
        Some(if done == of {
            Self::Passed
        } else {
            Self::Running { done, of }
        })
    }

    /// How much is done, in quarters, and never more than there is.
    pub fn quarters(self) -> usize {
        match self {
            Self::Passed | Self::Failed => 4,
            Self::Running { of: 0, .. } => 0,
            Self::Running { done, of } => done * 4 / of,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(checks: serde_json::Value, forge: Option<&str>, url: &str) -> ChangeRequest {
        let said = json!({
            "url": url, "title": "", "state": "open", "baseRefName": "", "headRefName": "",
            "isMerged": false, "checks": checks,
        });
        ChangeRequest::read(&serde_json::from_value(said).unwrap(), forge).unwrap()
    }

    #[test]
    fn checks_are_counted_by_what_they_mean() {
        let check = |status: &str, traits: &[&str]| json!({ "name": "one", "status": status, "url": null, "traits": traits });
        let checks = json!([
            check("success", &[]),
            check("success", &["manual"]),
            check("skipped", &[]),
            check("failure", &["warning"]),
            check("pending", &["warning", "action_required"]),
            check("success", &[]),
        ]);
        let url = "https://example.com/a/b/pull/1";
        let kinds = [
            (CheckKind::Passed, 2),
            (CheckKind::Warning, 1),
            (CheckKind::ActionRequired, 1),
            (CheckKind::Manual, 1),
        ];
        assert_eq!(read(checks, None, url).counts.unwrap(), kinds);
        assert_eq!(read(json!([]), None, url).counts, None);
    }

    #[test]
    fn some_places_have_a_page_for_checks() {
        let page = |forge, url| read(json!([]), forge, url).checks_page();
        assert_eq!(
            page(None, "https://example.com/a/b/pull/1/?x#y"),
            "https://example.com/a/b/pull/1/checks?x#y"
        );
        let merge_request = "https://example.com/a/-/merge_requests/1";
        assert_eq!(
            page(Some("gitlab"), merge_request),
            format!("{merge_request}/pipelines")
        );
        let pull = "https://example.com/a/b/pulls/1";
        assert_eq!(page(Some("gitea"), pull), pull);
    }
}
