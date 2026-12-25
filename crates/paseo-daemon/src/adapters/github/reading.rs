//! What the answers of `gh` mean. A value of a wrong kind counts as missing where Paseo takes it so.

use paseo_core::pull_requests::{
    AutoMerge, Candidate, Check, CheckResult, Facts, GitHubFacts, MergeRules, Mergeable,
    PullRequest, Review, Run, lasted, newest,
};
use paseo_core::remotes::{ProjectPath, Repository};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use url::Url;

/// Takes a value of a wrong kind for a missing one.
pub(super) fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    from: D,
) -> Result<T, D::Error> {
    let value = Value::deserialize(from)?;
    Ok(T::deserialize(value).unwrap_or_default())
}

#[derive(Deserialize)]
pub struct Named {
    login: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    number: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    url: String,
    #[serde(default, deserialize_with = "lenient")]
    title: String,
    #[serde(default, deserialize_with = "lenient")]
    state: String,
    #[serde(default, deserialize_with = "lenient")]
    is_draft: bool,
    #[serde(default, deserialize_with = "lenient")]
    base_ref_name: String,
    #[serde(default, deserialize_with = "lenient")]
    head_ref_name: String,
    head_ref_oid: Option<String>,
    updated_at: Option<String>,
    merged_at: Option<String>,
    #[serde(default)]
    status_check_rollup: Value,
    #[serde(default, deserialize_with = "lenient")]
    review_decision: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    mergeable: Option<String>,
    head_repository_owner: Option<Named>,
}

impl Found {
    /// `None` if it has no title or no address. `branch` is what was asked for, and `now` is in milliseconds.
    pub fn candidate(self, branch: &str, now: i64) -> Option<Candidate> {
        if self.url.is_empty() || self.title.is_empty() {
            return None;
        }
        let is_merged = self.merged_at.is_some_and(|at| !at.trim().is_empty());
        let state = match is_merged {
            true => "merged".to_owned(),
            false if self.state.trim().is_empty() => String::new(),
            false => self.state.to_lowercase(),
        };
        let head = match self.head_ref_name.is_empty() {
            true => branch.to_owned(),
            false => self.head_ref_name,
        };
        let pull_request = PullRequest {
            number: self.number,
            repository: repository(&self.url).map(ProjectPath::from),
            url: self.url,
            title: self.title,
            state,
            is_merged,
            is_draft: self.is_draft,
            base: self.base_ref_name,
            head,
            mergeable: match self.mergeable.as_deref() {
                Some("MERGEABLE") => Mergeable::Yes,
                Some("CONFLICTING") => Mergeable::Conflicts,
                _ => Mergeable::Unknown,
            },
            checks: checks(&self.status_check_rollup, now),
            review: match self.review_decision.as_deref() {
                Some("APPROVED") => Some(Review::Approved),
                Some("CHANGES_REQUESTED") => Some(Review::ChangesRequested),
                Some("REVIEW_REQUIRED") => Some(Review::Pending),
                _ => None,
            },
            facts: None,
        };
        Some(Candidate {
            pull_request,
            commit: self.head_ref_oid.filter(|id| !id.is_empty()),
            owner: self
                .head_repository_owner
                .and_then(|owner| owner.login)
                .filter(|login| !login.is_empty()),
            updated_at: self.updated_at.unwrap_or_default(),
        })
    }
}

/// The repository in the address of a pull request, on any host.
fn repository(address: &str) -> Option<Repository> {
    let address = Url::parse(address).ok()?;
    let parts: Vec<&str> = address
        .path()
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let [owner, name, "pull", ..] = parts[..] else {
        return None;
    };
    Some(Repository {
        owner: owner.to_owned(),
        name: name.to_owned(),
    })
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum Context {
    #[serde(rename_all = "camelCase")]
    CheckRun {
        name: String,
        database_id: Option<u64>,
        workflow_name: Option<String>,
        conclusion: Option<String>,
        status: Option<String>,
        details_url: Option<String>,
        started_at: Option<String>,
        completed_at: Option<String>,
        check_suite: Option<Suite>,
    },
    #[serde(rename_all = "camelCase")]
    StatusContext {
        context: String,
        state: Option<String>,
        target_url: Option<String>,
        created_at: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Suite {
    workflow_run: Option<WorkflowRun>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkflowRun {
    database_id: Option<u64>,
    workflow: Option<Workflow>,
}

#[derive(Deserialize)]
struct Workflow {
    name: Option<String>,
}

/// The checks of the newest commit. An old `gh` puts them one level deeper.
pub fn checks(rollup: &Value, now: i64) -> Vec<Check> {
    let contexts = rollup.as_array();
    let Some(contexts) = contexts.or_else(|| rollup.get("contexts")?.as_array()) else {
        return vec![];
    };
    let runs = contexts
        .iter()
        .filter_map(|it| Context::deserialize(it).ok());
    newest(runs.map(|context| context.run(now)).collect())
}

impl Context {
    fn run(self, now: i64) -> Run {
        match self {
            Self::CheckRun {
                name,
                database_id,
                workflow_name,
                conclusion,
                status,
                details_url,
                started_at,
                completed_at,
                check_suite,
            } => {
                let workflow_run = check_suite.and_then(|suite| suite.workflow_run);
                let (workflow_run, workflow) = match workflow_run {
                    Some(run) => (run.database_id, run.workflow),
                    None => (None, None),
                };
                // `gh` puts the name at the top, and GitHub itself deep down.
                let workflow = workflow_name.or(workflow.and_then(|workflow| workflow.name));
                let end = moment(completed_at.as_deref());
                let duration = lasted(
                    moment(started_at.as_deref()),
                    if end > 0 { end } else { now },
                );
                let last = completed_at.or(started_at);
                Run {
                    check: Check {
                        name,
                        result: match (status.as_deref(), conclusion.as_deref()) {
                            (Some("COMPLETED"), Some("SUCCESS")) => CheckResult::Success,
                            (
                                Some("COMPLETED"),
                                Some("FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED"),
                            ) => CheckResult::Failure,
                            (Some("COMPLETED"), Some("CANCELLED")) => CheckResult::Cancelled,
                            (Some("COMPLETED"), Some("SKIPPED" | "NEUTRAL")) => {
                                CheckResult::Skipped
                            }
                            _ => CheckResult::Pending,
                        },
                        url: details_url,
                        workflow: workflow.filter(|name| !name.trim().is_empty()),
                        duration,
                        run: database_id,
                        workflow_run,
                    },
                    recency: workflow_run
                        .and_then(|run| run.try_into().ok())
                        .unwrap_or_else(|| moment(last.as_deref())),
                }
            }
            Self::StatusContext {
                context,
                state,
                target_url,
                created_at,
            } => Run {
                check: Check {
                    name: context,
                    result: match state.as_deref() {
                        Some("SUCCESS") => CheckResult::Success,
                        Some("FAILURE" | "ERROR") => CheckResult::Failure,
                        _ => CheckResult::Pending,
                    },
                    url: target_url,
                    workflow: None,
                    duration: None,
                    run: None,
                    workflow_run: None,
                },
                recency: moment(created_at.as_deref()),
            },
        }
    }
}

/// Milliseconds since 1970, or 0 if there is no such time.
pub(super) fn moment(text: Option<&str>) -> i64 {
    let at = text.and_then(|text| text.parse::<jiff::Timestamp>().ok());
    at.map_or(0, jiff::Timestamp::as_millisecond)
}

/// What `gh repo view` says.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryView {
    owner: Option<Named>,
    name: Option<String>,
    parent: Option<Parent>,
    default_branch_ref: Option<Branch>,
}

#[derive(Deserialize)]
struct Parent {
    owner: Option<Named>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Branch {
    name: String,
}

impl RepositoryView {
    pub fn owner(&self) -> Option<&str> {
        let login = self.owner.as_ref()?.login.as_deref();
        login.filter(|login| !login.is_empty())
    }

    pub fn repository(&self) -> Option<Repository> {
        Some(Repository {
            owner: self.owner()?.to_owned(),
            name: self.name.clone().filter(|name| !name.is_empty())?,
        })
    }

    /// What this repository was copied from.
    pub fn parent(&self) -> Option<Repository> {
        let parent = self.parent.as_ref()?;
        let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        Some(Repository {
            owner: filled(&parent.owner.as_ref()?.login)?,
            name: filled(&parent.name)?,
        })
    }

    pub fn main_branch(&self) -> Option<&str> {
        Some(&self.default_branch_ref.as_ref()?.name)
    }
}

/// A pull request in GitHub's own list.
#[derive(Deserialize)]
pub struct Listed {
    pub number: u64,
    head: Option<ListedHead>,
}

#[derive(Deserialize)]
struct ListedHead {
    #[serde(default, deserialize_with = "lenient")]
    sha: String,
}

impl Listed {
    pub fn has(&self, commit: Option<&str>) -> bool {
        commit.is_some() && self.head.as_ref().map(|head| head.sha.as_str()) == commit
    }
}

/// What GitHub answers about merging.
#[derive(Deserialize)]
pub struct FactsAnswer {
    data: FactsData,
}

#[derive(Deserialize)]
struct FactsData {
    #[serde(default, deserialize_with = "lenient")]
    repository: Option<FactsRepository>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FactsRepository {
    #[serde(default, deserialize_with = "lenient")]
    auto_merge_allowed: bool,
    #[serde(default, deserialize_with = "lenient")]
    merge_commit_allowed: bool,
    #[serde(default, deserialize_with = "lenient")]
    squash_merge_allowed: bool,
    #[serde(default, deserialize_with = "lenient")]
    rebase_merge_allowed: bool,
    #[serde(default, deserialize_with = "lenient")]
    viewer_default_merge_method: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pull_request: Option<FactsPullRequest>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FactsPullRequest {
    #[serde(default, deserialize_with = "lenient")]
    merge_state_status: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    auto_merge_request: Option<FactsAutoMerge>,
    #[serde(default, deserialize_with = "lenient")]
    viewer_can_enable_auto_merge: bool,
    #[serde(default, deserialize_with = "lenient")]
    viewer_can_disable_auto_merge: bool,
    #[serde(default, deserialize_with = "lenient")]
    viewer_can_merge_as_admin: bool,
    #[serde(default, deserialize_with = "lenient")]
    viewer_can_update_branch: bool,
    #[serde(default, deserialize_with = "lenient")]
    is_merge_queue_enabled: bool,
    #[serde(default, deserialize_with = "lenient")]
    is_in_merge_queue: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FactsAutoMerge {
    #[serde(default, deserialize_with = "lenient")]
    enabled_at: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    merge_method: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    enabled_by: Option<Named>,
}

impl FactsAnswer {
    /// `None` if the pull request is gone.
    pub fn facts(self) -> Option<GitHubFacts> {
        let mut repository = self.data.repository?;
        let request = repository.pull_request.take()?;
        Some(repository.facts(request))
    }
}

impl FactsRepository {
    fn facts(&self, request: FactsPullRequest) -> GitHubFacts {
        GitHubFacts {
            merge_state: request.merge_state_status,
            auto_merge: request.auto_merge_request.map(|auto| AutoMerge {
                enabled_at: auto.enabled_at,
                method: auto.merge_method,
                enabled_by: auto.enabled_by.and_then(|by| by.login),
            }),
            can_enable_auto_merge: request.viewer_can_enable_auto_merge,
            can_disable_auto_merge: request.viewer_can_disable_auto_merge,
            can_merge_as_admin: request.viewer_can_merge_as_admin,
            can_update_branch: request.viewer_can_update_branch,
            rules: MergeRules {
                auto_merge: self.auto_merge_allowed,
                merge_commit: self.merge_commit_allowed,
                squash: self.squash_merge_allowed,
                rebase: self.rebase_merge_allowed,
                usual_method: self.viewer_default_merge_method.clone(),
            },
            has_merge_queue: request.is_merge_queue_enabled,
            is_in_merge_queue: request.is_in_merge_queue,
        }
    }
}

/// A repository in an answer about many pull requests.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Batched {
    #[serde(default, deserialize_with = "lenient")]
    owner: Option<Named>,
    #[serde(default, deserialize_with = "lenient")]
    is_fork: bool,
    #[serde(default, deserialize_with = "lenient")]
    parent: Option<Parent>,
    #[serde(default, deserialize_with = "lenient")]
    default_branch_ref: Option<Branch>,
    #[serde(flatten)]
    rules: FactsRepository,
    pull_requests: Nodes<Value>,
}

#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}

impl Batched {
    pub fn owner(&self) -> Option<&str> {
        self.owner.as_ref()?.login.as_deref()
    }

    pub fn is_fork(&self) -> bool {
        self.is_fork
    }

    pub fn parent(&self) -> Option<Repository> {
        let parent = self.parent.as_ref()?;
        Some(Repository {
            owner: parent.owner.as_ref()?.login.clone()?,
            name: parent.name.clone()?,
        })
    }

    pub fn main_branch(&self) -> Option<&str> {
        Some(&self.default_branch_ref.as_ref()?.name)
    }

    /// How many pull requests were in the answer, also those that are not usable.
    pub fn count(&self) -> usize {
        self.pull_requests.nodes.len()
    }

    /// Without their checks, which are in another answer.
    pub fn candidates(&self, branch: &str) -> Vec<Candidate> {
        let nodes = self.pull_requests.nodes.iter();
        let read = nodes.filter_map(|node| {
            let mut candidate = Found::deserialize(node).ok()?.candidate(branch, 0)?;
            let request = FactsPullRequest::deserialize(node).ok()?;
            let facts = self.rules.facts(request);
            candidate.pull_request.facts = Some(Facts::GitHub(facts));
            Some(candidate)
        });
        read.collect()
    }
}

/// The main branch of a repository in an answer about many.
pub fn main_branch(repository: &Value) -> Option<String> {
    let branch = Branch::deserialize(repository.get("defaultBranchRef")?);
    Some(branch.ok()?.name)
}

/// The checks of a pull request in an answer about many. `None` if it is not there.
pub fn batched_checks(repository: &Value, now: i64) -> Option<Vec<Check>> {
    let request = repository.get("pullRequest").filter(|it| it.is_object())?;
    let contexts = request.pointer("/commits/nodes/0/commit/statusCheckRollup/contexts/nodes");
    Some(contexts.map_or(vec![], |contexts| checks(contexts, now)))
}

/// What GitHub says about its limits beside an answer.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub limit: u64,
    pub remaining: u64,
    reset_at: String,
}

impl Limits {
    pub fn reset(&self) -> Option<jiff::Timestamp> {
        self.reset_at.parse().ok()
    }
}

/// When the limit of the questions in GraphQL starts again. This is what `gh api rate_limit` says.
pub fn reset(answer: &Value) -> Option<jiff::Timestamp> {
    let seconds = answer.pointer("/resources/graphql/reset")?.as_i64()?;
    jiff::Timestamp::from_second(seconds).ok()
}
