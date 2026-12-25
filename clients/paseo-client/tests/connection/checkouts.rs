//! Lives through random stories that the original app lived through, and has to ask for the same and
//! know the same of every folder.
//!
//! `clients/compare/record-checkouts.mjs` made them.

use std::collections::BTreeMap;
use std::fmt::{Display, Write};
use std::sync::{Arc, Mutex};

use paseo_client::checkouts::{
    Action, ActionKind, Fetched, ForgeAccess, MergeMethod, Part, Progress, ShownCheckout,
};
use paseo_client::frames::Frame;
use paseo_client::questions::Failure;
use paseo_protocol::Number;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::support::{Pong, Requests, Rig, ms, settings};

#[derive(Deserialize)]
struct Story {
    seed: u64,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    act: Act,
    /// What the original asked for.
    sent: Vec<Value>,
    /// The folders of which it knew something else after it.
    folders: BTreeMap<String, String>,
    /// The actions that came to an end, by number.
    settled: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case")]
enum Act {
    Wait {
        time: u64,
    },
    Connect,
    Watch {
        folder: String,
        part: Watched,
    },
    Unwatch {
        view: usize,
    },
    Renew {
        folder: String,
    },
    Run {
        folder: String,
        action: Does,
    },
    Opened {
        socket: usize,
    },
    Closed {
        socket: usize,
        code: u16,
        reason: String,
    },
    Say {
        socket: usize,
        text: String,
    },
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Watched {
    Status,
    PullRequest,
    Commits,
    Activity,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Does {
    Commit,
    Pull,
    Push,
    PullAndPush,
    Refresh,
    Create,
    MergeSquash,
    AutoRebase,
    AutoOff,
    MergeInto,
    MergeFrom,
    Discard,
}

impl From<Does> for Action {
    fn from(does: Does) -> Self {
        match does {
            Does::Commit => Self::Commit,
            Does::Pull => Self::Pull,
            Does::Push => Self::Push,
            Does::PullAndPush => Self::PullAndPush,
            Does::Refresh => Self::Refresh,
            Does::Create => Self::CreatePullRequest,
            Does::MergeSquash => Self::MergePullRequest(MergeMethod::Squash),
            Does::AutoRebase => Self::EnableAutoMerge(MergeMethod::Rebase),
            Does::AutoOff => Self::DisableAutoMerge,
            Does::MergeInto => Self::MergeInto("main".into()),
            Does::MergeFrom => Self::MergeFrom("main".into()),
            Does::Discard => Self::Discard(vec!["a.txt".into(), "b.txt".into()]),
        }
    }
}

const ACTIONS: [(&str, ActionKind); 12] = [
    ("commit", ActionKind::Commit),
    ("pull", ActionKind::Pull),
    ("push", ActionKind::Push),
    ("pull_and_push", ActionKind::PullAndPush),
    ("refresh", ActionKind::Refresh),
    ("create", ActionKind::CreatePullRequest),
    (
        "merge_squash",
        ActionKind::MergePullRequest(MergeMethod::Squash),
    ),
    (
        "auto_rebase",
        ActionKind::EnableAutoMerge(MergeMethod::Rebase),
    ),
    ("auto_off", ActionKind::DisableAutoMerge),
    ("merge_into", ActionKind::MergeInto),
    ("merge_from", ActionKind::MergeFrom),
    ("discard", ActionKind::Discard),
];

/// The app that the story is about.
struct App {
    rig: Rig,
    requests: Requests,
    views: Vec<(String, Part)>,
    runs: usize,
    renewals: usize,
    settled: Arc<Mutex<Vec<String>>>,
}

impl App {
    fn start() -> Self {
        let mut settings = settings();
        settings.checks_regularly = false;
        let mut rig = Rig::new(settings);
        rig.pong_by_default(Pong::After(ms(0)));
        rig.does_with_checkouts(|checkouts, connection, now| checkouts.follow(now, connection));
        Self {
            rig,
            requests: Requests::default(),
            views: vec![],
            runs: 0,
            renewals: 0,
            settled: Arc::default(),
        }
    }

    fn act(&mut self, act: Act) {
        let rig = &mut self.rig;
        match act {
            Act::Wait { time } => rig.advance(time),
            Act::Connect => rig.connect(),
            Act::Watch { folder, part } => {
                let part = match part {
                    Watched::Status => Part::Status,
                    Watched::PullRequest => Part::PullRequest,
                    Watched::Commits => Part::Commits,
                    Watched::Activity => Part::Activity,
                };
                rig.does_with_checkouts(|checkouts, connection, now| {
                    checkouts.watch(now, connection, &folder, part);
                });
                self.views.push((folder, part));
            }
            Act::Unwatch { view } => {
                let (folder, part) = self.views.remove(view);
                rig.does_with_checkouts(|checkouts, _, now| checkouts.unwatch(now, &folder, part));
            }
            Act::Renew { folder } => {
                let (number, settled) = (self.renewals, Arc::clone(&self.settled));
                self.renewals += 1;
                rig.does_with_checkouts(|checkouts, connection, now| {
                    checkouts.renew(now, connection, &folder, move || {
                        settled.lock().unwrap().push(format!("renewal {number}"));
                    });
                });
            }
            Act::Run { folder, action } => {
                let (number, settled) = (self.runs, Arc::clone(&self.settled));
                self.runs += 1;
                rig.does_with_checkouts(|checkouts, connection, now| {
                    checkouts.run(now, connection, &folder, action.into(), move |outcome| {
                        let outcome = outcome.map_or_else(|error| shown(&error), |()| "ok".into());
                        settled.lock().unwrap().push(format!("{number} {outcome}"));
                    });
                });
            }
            Act::Opened { socket } => rig.open(socket),
            Act::Closed {
                socket,
                code,
                reason,
            } => rig.close(socket, Some(code), &reason),
            Act::Say { socket, text } => {
                rig.receive(socket, Frame::Text(self.requests.name_in(text)));
            }
        }
        rig.advance(1);
    }

    fn describe(&self, folder: &str) -> String {
        let nothing = ShownCheckout::default();
        let shown = self.rig.checkouts.shown().get(folder);
        let shown = shown.map_or(&nothing, |shown| shown);
        let status = known(&shown.status, |own| match &own.git {
            None => "no git    ".into(),
            Some(git) => words_of([
                text(git.branch.as_ref()),
                text(git.base.as_ref()),
                git.is_dirty.to_string(),
                text(git.main_root.as_ref()),
                number(git.ahead_of_upstream.as_ref()),
            ]),
        });
        let pull_request = known(&shown.pull_request, |own| {
            let pull = own.pull_request.as_ref();
            let access = match own.access {
                ForgeAccess::Authenticated => "authenticated",
                ForgeAccess::Unauthenticated => "unauthenticated",
                ForgeAccess::NoProgram => "cli_missing",
                ForgeAccess::NoRemote => "no_remote",
                ForgeAccess::Error => "error",
            };
            words_of([
                number(pull.and_then(|pull| pull.number.as_ref())),
                text(pull.map(|pull| &pull.state)),
                access.into(),
                own.has_forge_features.to_string(),
            ])
        });
        let commits = known(&shown.commits, |own| {
            let commits = own.commits.iter().map(|commit| {
                let mark = if commit.is_on_base { "+" } else { "" };
                format!("{}{mark}", commit.about.short_sha)
            });
            let base = own.base.clone().unwrap_or_default();
            let all: Vec<_> = std::iter::once(base).chain(commits).collect();
            all.join(" ")
        });
        let activity = known(&shown.activity, |own| {
            let pull = shown.pull_request.value.as_deref();
            let pull = pull.and_then(|status| status.pull_request.as_ref());
            let of = number(pull.and_then(|pull| pull.number.as_ref()));
            format!("{of}: {}", own.items.len())
        });
        let actions = ACTIONS.iter().filter_map(|(name, kind)| {
            let progress = match shown.progress(*kind) {
                Progress::Idle => return None,
                Progress::Running => "pending",
                Progress::Done => "success",
            };
            Some(format!("{name} {progress}"))
        });
        let actions = actions.collect::<Vec<_>>().join(" ");
        [status, pull_request, commits, activity, actions].join(" | ")
    }
}

fn text(value: Option<&impl Display>) -> String {
    value.map(ToString::to_string).unwrap_or_default()
}

fn number(number: Option<&Number>) -> String {
    number.map_or_else(String::new, |number| serde_json::to_string(number).unwrap())
}

fn words_of<const COUNT: usize>(words: [String; COUNT]) -> String {
    words.join(" ")
}

/// What the user gets to see after an action.
fn shown(failure: &Failure) -> String {
    match failure {
        // The interface has its own words for this.
        Failure::Refused {
            error,
            in_answer: true,
            ..
        } if error.is_empty() => "workspace.fileActions.confirmRevert.failed".into(),
        other => other.to_string(),
    }
}

fn words(failure: &impl Display) -> String {
    failure.to_string()
}

fn known<T>(fetched: &Fetched<T>, write: impl FnOnce(&T) -> String) -> String {
    let all = [
        fetched.value.as_deref().map(write).unwrap_or_default(),
        if fetched.is_loading { "loading" } else { "" }.into(),
        fetched.failure.as_ref().map(words).unwrap_or_default(),
    ];
    let all = all.join("/");
    if all == "//" { String::new() } else { all }
}

#[test]
fn it_knows_of_folders_what_the_original_knew() {
    compare(include_str!("../original-checkouts.jsonl"));
}

#[test]
#[ignore = "clients/compare/record-checkouts.mjs records new stories for it"]
fn new_folders_go_the_same_way() {
    let file = std::env::var("PASEO_STORIES").unwrap();
    compare(&std::fs::read_to_string(file).unwrap());
}

fn compare(stories: &str) {
    let mut failed = String::new();
    let mut failures = 0;
    for story in stories.lines() {
        let story: Story = serde_json::from_str(story).unwrap();
        let mut app = App::start();
        let mut folders = BTreeMap::new();
        for (number, step) in story.steps.into_iter().enumerate() {
            let what = format!("{:.300}", format!("{:?}", step.act));
            app.act(step.act);
            let sent = app.requests.take_by_kind(&mut app.rig);
            folders.extend(step.folders);
            let mut wrong = String::new();
            for (folder, original) in &folders {
                let own = app.describe(folder);
                if own != *original {
                    write!(
                        wrong,
                        "\n  {folder}\n    original {original}\n    port     {own}"
                    )
                    .unwrap();
                }
            }
            let mut settled = std::mem::take(&mut *app.settled.lock().unwrap());
            settled.sort();
            if settled != step.settled {
                write!(
                    wrong,
                    "\n  original ends {:?}\n  port ends     {settled:?}",
                    step.settled
                )
                .unwrap();
            }
            if sent != step.sent {
                write!(
                    wrong,
                    "\n  original asks {:?}\n  port asks     {sent:?}",
                    step.sent
                )
                .unwrap();
            }
            if !wrong.is_empty() {
                failures += 1;
                if failures <= 3 {
                    writeln!(failed, "story {}, step {number}: {what}{wrong}", story.seed).unwrap();
                }
                break;
            }
        }
    }
    assert_eq!(failures, 0, "stories went another way\n{failed}");
}

/// The original keeps this in the screen, which the stories do not look at.
#[test]
fn the_activity_of_the_last_pull_request_stays_until_the_next_one_came() {
    let mut rig = Rig::connected();
    let answer = |rig: &mut Rig, kind: &str, mut payload: Value| {
        let asked = rig.sent.iter().map(|(_, sent)| &sent["message"]);
        let mut asked = asked.filter(|asked| asked["type"] == format!("{kind}_request"));
        payload["requestId"] = asked.next_back().unwrap()["requestId"].clone();
        payload["cwd"] = "/repo".into();
        let message = json!({ "type": format!("{kind}_response"), "payload": payload });
        rig.say(0, &message);
    };
    let pull = |number: u32| {
        let status = json!({
            "number": number, "url": "", "title": "x", "state": "open", "baseRefName": "main",
            "headRefName": "x", "isMerged": false, "repoOwner": "somebody", "repoName": "something",
        });
        json!({ "status": status, "githubFeaturesEnabled": true, "error": null })
    };
    let shown = |rig: &Rig| {
        let shown = Arc::clone(rig.checkouts.shown().get("/repo").unwrap());
        let activity = shown.activity_to_show().cloned();
        activity.map(|activity| activity.items.len())
    };
    let items = |count: usize| {
        let item = |id| json!({ "kind": "comment", "id": format!("{id}"), "author": "x", "body": "x", "createdAt": 1, "url": "" });
        let items: Vec<_> = (0..count).map(item).collect();
        json!({ "prNumber": 1, "items": items, "truncated": false, "error": null })
    };

    rig.does_with_checkouts(|all, connection, now| {
        all.watch(now, connection, "/repo", Part::Activity);
    });
    answer(&mut rig, "checkout_pr_status", pull(1));
    assert_eq!(shown(&rig), None);
    answer(&mut rig, "pull_request_timeline", items(2));
    assert_eq!(shown(&rig), Some(2));

    rig.does_with_checkouts(|all, connection, now| all.renew(now, connection, "/repo", || {}));
    answer(&mut rig, "checkout_pr_status", pull(2));
    assert_eq!(shown(&rig), Some(2));
    answer(&mut rig, "pull_request_timeline", items(1));
    assert_eq!(shown(&rig), Some(1));

    rig.does_with_checkouts(|all, _, now| all.unwatch(now, "/repo", Part::Activity));
    assert_eq!(shown(&rig), None);
}
