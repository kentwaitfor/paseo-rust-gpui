//! Lives through random stories that the original app lived through, and has to ask for the same
//! and know the same.
//!
//! `clients/compare/record-directory.mjs` made them.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

use paseo_client::directory::{
    Agent, ArchiveWish, Directory, Intent, IntentId, Placement, Progress, Shown, Turn, Wanted,
    WishId, WishNews,
};
use paseo_client::frames::Frame;
use paseo_protocol::{
    CreationSnapshotWorkspace, CreationSnapshotWorkspaceStatus, WorkspaceProjectDescriptorPayload,
};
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
    #[serde(flatten)]
    known: Known,
    progress: String,
    /// What became of what the user wanted of agents.
    news: String,
}

/// What an app could see after it.
#[derive(Debug, Deserialize, PartialEq)]
struct Known {
    agents: String,
    workspaces: String,
    projects: String,
    archiving: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case")]
enum Act {
    Wait {
        time: u64,
    },
    Connect,
    Want {
        wanted: bool,
    },
    Refresh,
    Intend {
        workspace: String,
        undo: bool,
    },
    Settle {
        number: usize,
        agreed: bool,
    },
    Archive {
        wishes: Vec<Wish>,
        together: bool,
        now: bool,
    },
    Hurry,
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

#[derive(Debug, Deserialize)]
struct Wish {
    agent: String,
    archived: bool,
    shows: bool,
    was: bool,
}

struct Player {
    rig: Rig,
    requests: Requests,
    intents: Vec<IntentId>,
    /// What the last archive of each workspace hid.
    hidden: HashMap<String, Box<CreationSnapshotWorkspace>>,
    /// The original does not say of wishes that went together that the history is another one.
    wishes: Vec<(WishId, bool)>,
}

impl Player {
    fn act(&mut self, act: Act) {
        let rig = &mut self.rig;
        match act {
            Act::Wait { time } => rig.advance(time),
            Act::Connect => rig.connect(),
            Act::Want { wanted } => rig.does_with_directory(|directory, connection, now| {
                directory.set_wanted(now, connection, wanted);
            }),
            Act::Refresh => rig.does_with_directory(|directory, connection, now| {
                directory.refresh(now, connection);
            }),
            Act::Intend { workspace, undo } => {
                let directory = &mut rig.directory;
                let intent = if undo {
                    Intent::Undo(self.hidden.get(&workspace).cloned())
                } else {
                    if let Some(own) = directory.shown().workspaces.get(&workspace) {
                        self.hidden.insert(workspace.clone(), Box::new(own.clone()));
                    }
                    Intent::Archive
                };
                self.intents.push(directory.intend(&workspace, intent));
            }
            Act::Settle { number, agreed } => {
                let id = &self.intents[number];
                if agreed {
                    rig.directory.agreed(id);
                } else {
                    rig.directory.refused(id);
                }
            }
            Act::Archive {
                wishes,
                together,
                now: at_once,
            } => rig.does_with_directory(|directory, connection, now| {
                let shown = directory.shown().agents.clone();
                let mut wishes = wishes.into_iter().map(|wish| ArchiveWish {
                    at_once,
                    shows: wish.shows,
                    was: shown
                        .get(&wish.agent)
                        .filter(|_| wish.was)
                        .cloned()
                        .map(Arc::new),
                    ..ArchiveWish::new(
                        wish.agent,
                        if wish.archived {
                            Wanted::Archived
                        } else {
                            Wanted::Active
                        },
                    )
                });
                let ids = if together {
                    directory.archive_all(now, connection, wishes.collect())
                } else {
                    vec![directory.archive(now, connection, wishes.next().unwrap())]
                };
                let ids = ids.into_iter().map(|id| (id, together));
                self.wishes.extend(ids);
            }),
            Act::Hurry => rig.does_with_directory(|directory, connection, now| {
                directory.hurry_archiving(now, connection);
            }),
            Act::Opened { socket } => rig.open(socket),
            Act::Closed {
                socket,
                code,
                reason,
            } => rig.close(socket, Some(code), &reason),
            Act::Say { socket, text } => {
                let text = self.requests.name_in(text);
                rig.receive(socket, Frame::Text(text));
            }
        }
    }
}

impl Player {
    fn news(&mut self) -> String {
        let news = self.rig.directory.take_wish_news();
        let news = news.into_iter().filter_map(|(id, news)| {
            let mut wishes = self.wishes.iter();
            let number = wishes.position(|(wish, _)| *wish == id).unwrap();
            let what = match news {
                WishNews::Diverged if self.wishes[number].1 => return None,
                WishNews::Diverged => "diverged",
                WishNews::Done => "done",
                WishNews::Refused(_) => "refused",
                WishNews::Over => "over",
            };
            Some(format!("{} {what}", number + 1))
        });
        sorted(news.collect())
    }
}

fn sorted(mut lines: Vec<String>) -> String {
    lines.sort();
    lines.join(" ")
}

fn known(shown: &Shown) -> Known {
    let workspaces = &shown.workspaces;
    Known {
        agents: sorted(shown.agents.iter().map(agent).collect()),
        workspaces: sorted(workspaces.iter().map(workspace).collect()),
        projects: sorted(workspaces.projects().map(project).collect()),
        archiving: sorted(
            (shown.archiving.iter())
                .map(|(id, wanted)| match wanted {
                    Wanted::Active => format!("{id}|active"),
                    Wanted::Archived => format!("{id}|archived"),
                })
                .collect(),
        ),
    }
}

fn turn(turn: &Turn) -> String {
    match turn {
        Turn::Idle { .. } => "idle".into(),
        Turn::Next { .. } => "next".into(),
        Turn::Open(turn) => {
            let started = turn.started.map(|time| time.0.to_string());
            let id = turn.id.as_deref().unwrap_or_default();
            format!("{id}@{}", started.unwrap_or_default())
        }
    }
}

fn agent(agent: &Agent) -> String {
    let said = &agent.said;
    let usage = said.last_usage.as_ref().and_then(|one| one.input_tokens);
    let metric = said.session_metrics.as_ref().and_then(|all| all.first());
    let place = match &agent.placement {
        Placement::Project(project) => &project.project_name,
        Placement::Nowhere => "nowhere",
        // As the original names a project after its folder.
        Placement::Unsaid => said.cwd.rsplit('/').next().unwrap(),
    };
    [
        &said.id,
        &said.updated_at,
        said.title.as_deref().unwrap_or_default(),
        said.workspace_id.as_deref().unwrap_or_default(),
        &usage.map(|tokens| tokens.0.to_string()).unwrap_or_default(),
        metric
            .map(|metric| metric.value.as_str())
            .unwrap_or_default(),
        place,
        &turn(&agent.turn),
        said.archived_at
            .iter()
            .flatten()
            .next()
            .unwrap_or(&String::new()),
    ]
    .join("|")
}

fn workspace(one: &CreationSnapshotWorkspace) -> String {
    let scripts = one.scripts.iter().flatten();
    let scripts: Vec<_> = scripts.map(|script| script.script_name.as_str()).collect();
    [
        &one.id,
        &one.name,
        one.project_id.as_deref().unwrap_or_default(),
        one.project_display_name.as_deref().unwrap_or_default(),
        one.project_custom_name
            .as_ref()
            .and_then(Option::as_deref)
            .unwrap_or_default(),
        &scripts.join(","),
    ]
    .join("|")
}

fn project(one: &WorkspaceProjectDescriptorPayload) -> String {
    let custom = one
        .project_custom_name
        .as_ref()
        .and_then(Option::as_deref)
        .unwrap_or_default();
    [&one.project_id, &one.project_display_name, custom].join("|")
}

#[test]
fn it_knows_what_the_original_knew() {
    compare(include_str!("../original-directory.jsonl"));
}

#[test]
#[ignore = "clients/compare/record-directory.mjs records new stories for it"]
fn a_new_directory_goes_the_same_way() {
    let file = std::env::var("PASEO_STORIES").unwrap();
    compare(&std::fs::read_to_string(file).unwrap());
}

/// Another device can pin a workspace before the daemon answers that it made it.
#[test]
fn the_answer_about_a_new_workspace_does_not_undo_what_happened_to_it_since() {
    let workspace = |more: Value| -> CreationSnapshotWorkspace {
        let mut said = json!({
            "id": "w", "projectId": "p", "projectDisplayName": "One", "projectRootPath": "/one",
            "workspaceDirectory": "/one", "projectKind": "git", "workspaceKind": "worktree",
            "name": "two", "status": "done", "activityAt": null,
        });
        let more = more.as_object().unwrap().clone();
        said.as_object_mut().unwrap().extend(more);
        serde_json::from_value(said).unwrap()
    };
    let mut directory = Directory::default();
    let pinned = json!({ "pinnedAt": "2026-01-01T00:00:00.000Z" });
    directory.accept_workspace(workspace(pinned), false);
    directory.accept_workspace(workspace(json!({})), true);
    let shown = directory.shown().workspaces.get("w").unwrap();
    assert!(shown.pinned_at.is_some());
    assert_eq!(shown.status, CreationSnapshotWorkspaceStatus::Done);
}

fn compare(stories: &str) {
    let mut failed = String::new();
    let mut failures = 0;
    for story in stories.lines() {
        let story: Story = serde_json::from_str(story).unwrap();
        let mut settings = settings();
        settings.checks_regularly = false;
        let mut player = Player {
            rig: Rig::new(settings),
            requests: Requests::default(),
            intents: vec![],
            hidden: HashMap::new(),
            wishes: vec![],
        };
        player.rig.pong_by_default(Pong::After(ms(0)));
        for (number, step) in story.steps.into_iter().enumerate() {
            let act = format!("{:.200}", format!("{:?}", step.act));
            player.act(step.act);
            player.rig.advance(1);
            let sent = player.requests.take_by_content(&mut player.rig);
            let news = player.news();
            let known = known(player.rig.directory.shown());
            let progress = match &player.rig.directory.shown().agents_progress {
                // The original only says what the last refresh came to.
                Progress::Waiting => &step.progress,
                Progress::Loading => "loading",
                Progress::Ready => "ready",
                Progress::Failed(_) => "failed",
            };
            if sent != step.sent
                || known != step.known
                || progress != step.progress
                || news != step.news
            {
                failures += 1;
                if failures <= 3 {
                    let list = |all: &[Value]| {
                        all.iter()
                            .map(|one| format!("\n    {one}"))
                            .collect::<String>()
                    };
                    writeln!(
                        failed,
                        "story {}, step {number}: {act}\n  original {:?} {} {}{}\n  port     {known:?} {progress} {news}{}",
                        story.seed, step.known, step.progress, step.news, list(&step.sent), list(&sent),
                    )
                    .unwrap();
                }
                break;
            }
        }
    }
    assert_eq!(failures, 0, "stories went another way\n{failed}");
}
