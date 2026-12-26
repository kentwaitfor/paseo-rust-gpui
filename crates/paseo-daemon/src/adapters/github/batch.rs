//! Asks about many pull requests at once, for the regular looks. GitHub allows only so many questions in an hour.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use jiff::Timestamp;
use paseo_core::pull_requests::{Budget, Check, PullRequest, pick};
use paseo_core::remotes::Repository;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::reading::{Batched, Limits, batched_checks, main_branch, reset};
use super::{Answers, Failure, GitHub, Place, TOOL, Wanted, is_about_the_limit, now};

/// How many pull requests one question is about.
pub(super) const TOGETHER: usize = 25;
/// How many pull requests of a branch GitHub returns. A full page may leave the right one out.
const PAGE: usize = 10;
/// A fork of a fork of a fork is as far as it goes.
const FORKS: usize = 3;
/// GitHub's clock and ours can differ.
const GRACE: Duration = Duration::from_secs(1);
/// How long the checks of a closed pull request count on a company's own GitHub.
const FINISHED: Duration = Duration::from_secs(10 * 60);
/// How many of those to remember.
const REMEMBERED: usize = 512;

const QUEUE: &str = "isMergeQueueEnabled isInMergeQueue";
const REQUEST: &str = "
fragment PaseoPollPullRequest on PullRequest {
  number
  url
  title
  state
  isDraft
  baseRefName
  headRefName
  headRefOid
  updatedAt
  mergedAt
  mergeable
  reviewDecision
  headRepositoryOwner {
    login
  }
  mergeStateStatus
  autoMergeRequest {
    enabledAt
    mergeMethod
    enabledBy {
      login
    }
  }
  viewerCanEnableAutoMerge
  viewerCanDisableAutoMerge
  viewerCanMergeAsAdmin
  viewerCanUpdateBranch
  isMergeQueueEnabled isInMergeQueue
}";
const REPOSITORY: &str = "
    owner { login }
    defaultBranchRef { name }
    isFork
    parent { owner { login } name }
    autoMergeAllowed
    mergeCommitAllowed
    squashMergeAllowed
    rebaseMergeAllowed
    viewerDefaultMergeMethod";
const CHECKS: &str = "
      commits(last: 1) {
        nodes {
          commit {
            statusCheckRollup {
              contexts(first: 100) {
                nodes {
                  __typename
                  ... on CheckRun {
                    databaseId name status conclusion detailsUrl startedAt completedAt
                    checkSuite { workflowRun { databaseId workflow { name } } }
                  }
                  ... on StatusContext { context state targetUrl createdAt }
                }
              }
            }
          }
        }
      }";

/// What the answers were that a later question can use.
#[derive(Default)]
pub struct Memory {
    /// Where the pull requests of a fork are, and who has their branches.
    forks: Mutex<HashMap<String, (Repository, String)>>,
    /// The checks of closed pull requests do not change any more.
    finished: Mutex<HashMap<String, Finished>>,
    /// Until when there should be no more questions for each host.
    pauses: Mutex<HashMap<String, Timestamp>>,
}

/// What came out of a question of the regular looks.
pub(super) struct Heard {
    pub answer: Result<Answer, Failure>,
    /// The host should not be asked before this. An answer that came with it still counts.
    pub pause: Option<Timestamp>,
}

#[derive(Default)]
pub(super) struct Answer {
    /// The parts by their names, also if others failed.
    pub data: Map<String, Value>,
    /// What GitHub says about the parts that failed, as a list.
    pub errors: Value,
}

struct Finished {
    checks: Vec<Check>,
    /// Until when they count on a company's own GitHub.
    until: Option<Instant>,
}

/// A pull request to ask for in one question.
struct Item<'a> {
    index: usize,
    wanted: &'a Wanted,
    origin: Repository,
    /// Where the pull request is.
    at: Repository,
    /// Who has the branch, if it is not the repository's own.
    owner: Option<String>,
}

/// What to do about one of them after the first question.
enum Next {
    Done(Box<Result<Option<PullRequest>, Failure>>),
    /// It is where this repository was copied from.
    Elsewhere,
    /// Only the longer way can tell.
    Ask,
    /// Its checks are missing. They can be remembered under this name.
    Checks(Box<PullRequest>, Option<String>),
}

impl Next {
    fn done(result: Result<Option<PullRequest>, Failure>) -> Self {
        Self::Done(Box::new(result))
    }
}

type Each = Vec<Option<Result<Option<PullRequest>, Failure>>>;

impl GitHub {
    /// All on the same host.
    pub async fn pull_requests(&self, wanted: &[Wanted]) -> Answers {
        let mut each: Each = wanted.iter().map(|_| None).collect();
        let mut pause = None;
        for (page, chunk) in wanted.chunks(TOGETHER).enumerate() {
            if pause.is_none() {
                pause = self.ask(page * TOGETHER, chunk, &mut each).await.err();
            }
        }
        let missing = || {
            Err(match pause {
                Some(until) => Failure::Paused(until),
                None => missing("a pull request"),
            })
        };
        let each = each.into_iter().map(|one| one.unwrap_or_else(missing));
        Answers {
            each: each.collect(),
            pause,
        }
    }

    /// Fills in the answers from `start` on. Fails if GitHub allows no more such questions until some time.
    async fn ask(&self, start: usize, wanted: &[Wanted], each: &mut Each) -> Result<(), Timestamp> {
        let (mut left, mut long) = (vec![], vec![]);
        for (index, wanted) in wanted.iter().enumerate() {
            let index = start + index;
            match wanted.place.repository() {
                Some(origin) => left.push(Item {
                    index,
                    wanted,
                    at: origin.clone(),
                    origin,
                    owner: None,
                }),
                None => long.push((index, wanted)),
            }
        }
        for _ in 0..=FORKS {
            if left.is_empty() {
                break;
            }
            for item in &mut left {
                let known = locked(&self.memory.forks).get(&item.key()).cloned();
                if let Some((parent, owner)) = known {
                    (item.at, item.owner) = (parent, Some(owner));
                }
            }
            let place = &left[0].wanted.place;
            let answer = match self
                .question(
                    place,
                    "PaseoBatchPullRequestStatus",
                    &requests(&left),
                    REQUEST,
                )
                .await?
            {
                Ok(answer) => answer,
                Err(failure) => {
                    for item in &left {
                        each[item.index] = Some(Err(failure.clone()));
                    }
                    break;
                }
            };
            let (mut elsewhere, mut unchecked) = (vec![], vec![]);
            for (at, item) in left.into_iter().enumerate() {
                match self.next(at, &item, &answer) {
                    Next::Done(result) => each[item.index] = Some(*result),
                    Next::Elsewhere => elsewhere.push(item),
                    Next::Ask => long.push((item.index, item.wanted)),
                    Next::Checks(found, name) => unchecked.push((item, found, name)),
                }
            }
            self.add_checks(unchecked, each).await?;
            left = elsewhere;
        }
        let long = long.into_iter().map(async |(index, wanted)| {
            let found = self.pull_request(&wanted.place, &wanted.search).await;
            (index, found)
        });
        for (index, found) in join_all(long).await {
            each[index] = Some(found);
        }
        Ok(())
    }

    fn next(&self, at: usize, item: &Item, answer: &Map<String, Value>) -> Next {
        let alias = answer.get(&format!("t{at}"));
        let Some(Ok(repository)) = alias.map(Batched::deserialize) else {
            return Next::done(Err(missing(&item.at)));
        };
        if repository.is_fork()
            && let Some(parent) = repository.parent()
        {
            let owner = repository.owner().unwrap_or(&item.at.owner).to_owned();
            let mut forks = locked(&self.memory.forks);
            make_room(&mut forks);
            forks.insert(item.key(), (parent, owner));
            return Next::Elsewhere;
        }
        let search = &item.wanted.search;
        let mut candidates = repository.candidates(&search.branch);
        let owner = search.owner.as_deref().or(item.owner.as_deref());
        if owner.is_none() {
            // Forks can have a branch of the same name.
            let own = repository.owner().unwrap_or(&item.at.owner);
            candidates.retain(|one| {
                let owner = one.owner.as_deref();
                owner.is_some_and(|owner| owner.eq_ignore_ascii_case(own))
            });
        }
        let Some(found) = pick(candidates, &search.branch, owner, search.commit.as_deref()) else {
            return match repository.is_fork() || repository.count() >= PAGE {
                true => Next::Ask,
                false => Next::done(Ok(None)),
            };
        };
        let request = found.pull_request;
        if request.is_open() {
            return Next::Checks(Box::new(request), None);
        }
        let main = match item.at.is(&item.origin) {
            true => repository.main_branch().map(str::to_owned),
            false => answer.get(&format!("origin{at}")).and_then(main_branch),
        };
        if main.as_ref() == Some(&search.local) {
            return Next::done(Ok(None));
        }
        let host = item.wanted.place.host.as_deref().unwrap_or_default();
        let name = request.commit.as_ref().zip(request.number);
        let name = name.map(|(commit, number)| format!("{host} {} {number} {commit}", item.at));
        let finished = locked(&self.memory.finished);
        let known = name.as_ref().and_then(|name| finished.get(name));
        match known.filter(|it| it.until.is_none_or(|until| until > Instant::now())) {
            Some(finished) => Next::done(Ok(Some(PullRequest {
                checks: finished.checks.clone(),
                ..request
            }))),
            None => Next::Checks(Box::new(request), name),
        }
    }

    async fn add_checks(
        &self,
        requests: Vec<(Item<'_>, Box<PullRequest>, Option<String>)>,
        each: &mut Each,
    ) -> Result<(), Timestamp> {
        let Some((first, ..)) = requests.first() else {
            return Ok(());
        };
        let mut asked = String::new();
        for (at, (item, request, _)) in requests.iter().enumerate() {
            let number = request.number.unwrap_or_default();
            let repository = repository(&item.at);
            let _ = write!(
                asked,
                "\n  t{at}: {repository} {{\n    pullRequest(number: {number}) {{{CHECKS}\n    }}\n  }}",
            );
        }
        let answer = self
            .question(
                &first.wanted.place,
                "PaseoBatchPullRequestChecks",
                &asked,
                "",
            )
            .await?;
        for (at, (item, mut request, name)) in requests.into_iter().enumerate() {
            let checks = match &answer {
                Ok(answer) => answer
                    .get(&format!("t{at}"))
                    .and_then(|alias| batched_checks(alias, now()))
                    .ok_or_else(|| missing(&item.at)),
                Err(failure) => Err(failure.clone()),
            };
            each[item.index] = Some(checks.map(|checks| {
                request.checks = checks;
                if let Some(name) = name.filter(|_| !request.has_running_checks()) {
                    let is_company = item.wanted.place.host.is_some();
                    let until = is_company.then(|| Instant::now() + FINISHED);
                    let mut finished = locked(&self.memory.finished);
                    make_room(&mut finished);
                    let checks = request.checks.clone();
                    finished.insert(name, Finished { checks, until });
                }
                Some(*request)
            }));
        }
        Ok(())
    }

    /// Returns the parts of the answer by their names, also if other parts failed. The outer failure is the time until
    /// which there should be no more questions.
    async fn question(
        &self,
        place: &Place,
        name: &str,
        asked: &str,
        fragment: &str,
    ) -> Result<Result<Map<String, Value>, Failure>, Timestamp> {
        let Heard { answer, pause } = self.poll(place, name, asked, fragment).await;
        match pause {
            Some(until) => Err(until),
            None => Ok(answer.map(|answer| answer.data)),
        }
    }

    /// Until when the regular looks leave the rest of what a host allows to the user.
    pub fn paused_until(&self, host: &str) -> Option<Timestamp> {
        let until = locked(&self.memory.pauses).get(host).copied()?;
        (until > Timestamp::now()).then_some(until)
    }

    /// Asks one question of the regular looks.
    pub(super) async fn poll(
        &self,
        place: &Place,
        name: &str,
        asked: &str,
        fragment: &str,
    ) -> Heard {
        let host = place.host.as_deref().unwrap_or("github.com");
        if let Some(until) = self.paused_until(host) {
            return Heard {
                answer: Err(Failure::Paused(until)),
                pause: Some(until),
            };
        }
        let heard = self.poll_now(place, name, asked, fragment).await;
        if let Some(until) = heard.pause {
            let mut pauses = locked(&self.memory.pauses);
            let known = pauses.entry(host.to_owned()).or_insert(until);
            *known = until.max(*known);
        }
        heard
    }

    async fn poll_now(&self, place: &Place, name: &str, asked: &str, fragment: &str) -> Heard {
        let send = async |fragment: &str| {
            let query = format!(
                "query=query {name} {{\n  rateLimit {{ limit remaining resetAt }}{asked}\n}}\n{fragment}"
            );
            self.run(place, &["api", "graphql", "-f", &query]).await
        };
        let mut printed = send(fragment).await;
        // An older GitHub of a company has no merge queue.
        if let Err(failure) = &printed
            && (failure.says("ismergequeueenabled") || failure.says("isinmergequeue"))
            && ["doesn't exist", "cannot query field", "undefinedfield"]
                .iter()
                .any(|words| failure.says(words))
        {
            printed = send(&fragment.replace(QUEUE, "")).await;
        }
        let read = |printed: &str| {
            let mut answer: Value = serde_json::from_str(printed).ok()?;
            let errors = answer.get_mut("errors").map(Value::take);
            match answer.get_mut("data")?.take() {
                Value::Object(data) => Some(Answer {
                    data,
                    errors: errors.unwrap_or_default(),
                }),
                _ => None,
            }
        };
        let only = |answer| Heard {
            answer,
            pause: None,
        };
        let answer = match printed {
            Ok(printed) => read(&printed).unwrap_or_default(),
            Err(failure) if is_about_the_limit(&failure) => {
                let limits = self.run(place, &["api", "rate_limit"]).await;
                let limits = limits.ok().and_then(|it| serde_json::from_str(&it).ok());
                return Heard {
                    answer: Err(failure),
                    pause: limits.as_ref().and_then(reset).map(|at| at + GRACE),
                };
            }
            Err(Failure::Refused {
                tool,
                command,
                said,
                printed,
            }) => match read(&printed) {
                Some(answer) => answer,
                None => {
                    return only(Err(Failure::Refused {
                        tool,
                        command,
                        said,
                        printed,
                    }));
                }
            },
            Err(failure) => return only(Err(failure)),
        };
        let limits = answer.data.get("rateLimit").map(Limits::deserialize);
        let limits = limits.and_then(Result::ok).filter(|limits| {
            let budget = Budget {
                limit: limits.limit,
                remaining: limits.remaining,
            };
            budget.is_low()
        });
        Heard {
            pause: limits.and_then(|limits| Some(limits.reset()? + GRACE)),
            answer: Ok(answer),
        }
    }
}

impl Item<'_> {
    fn key(&self) -> String {
        let host = self.wanted.place.host.as_deref().unwrap_or_default();
        format!("{host} {}", self.origin)
    }
}

/// The parts of the question for the pull requests of these branches.
fn requests(items: &[Item]) -> String {
    let mut asked = String::new();
    for (at, item) in items.iter().enumerate() {
        let branch = json!(item.wanted.search.branch);
        let _ = write!(
            asked,
            "\n  t{at}: {} {{{REPOSITORY}
    pullRequests(headRefName: {branch}, first: {PAGE}, orderBy: {{field: CREATED_AT, direction: DESC}}) {{
      nodes {{ ...PaseoPollPullRequest }}
    }}
  }}",
            repository(&item.at),
        );
        if !item.at.is(&item.origin) {
            let origin = repository(&item.origin);
            let _ = write!(
                asked,
                "\n  origin{at}: {origin} {{ defaultBranchRef {{ name }} }}"
            );
        }
    }
    asked
}

pub(super) fn repository(it: &Repository) -> String {
    // Texts in GraphQL are written as in JSON.
    let (owner, name) = (json!(it.owner), json!(it.name));
    format!("repository(owner: {owner}, name: {name})")
}

fn missing(what: impl std::fmt::Display) -> Failure {
    Failure::Refused {
        tool: TOOL,
        command: "api graphql".into(),
        said: format!("the answer is missing {what}"),
        printed: String::new(),
    }
}

/// It is only a memory, so forgetting is always right.
fn make_room<T>(map: &mut HashMap<String, T>) {
    if map.len() >= REMEMBERED {
        map.clear();
    }
}

pub(super) fn locked<T>(map: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is a single step, so the maps are whole after a panic.
    map.lock().unwrap_or_else(PoisonError::into_inner)
}
