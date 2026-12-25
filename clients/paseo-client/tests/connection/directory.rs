//! Lives through random stories that the original app lived through, and has to ask for the same
//! and know the same.
//!
//! `clients/compare/record-directory.mjs` made them.

use std::collections::HashMap;
use std::fmt::Write;

use paseo_client::directory::{Agent, Intent, IntentId, Placement, Progress, Shown, Turn};
use paseo_client::frames::Frame;
use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceProjectDescriptorPayload};
use serde::Deserialize;
use serde_json::Value;

use crate::support::{Pong, Rig, ms, settings};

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
}

/// What an app could see after it.
#[derive(Debug, Deserialize, PartialEq)]
struct Known {
    agents: String,
    workspaces: String,
    projects: String,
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

struct Player {
    rig: Rig,
    requests: Vec<String>,
    intents: Vec<IntentId>,
    /// What the last archive of each workspace hid.
    hidden: HashMap<String, Box<CreationSnapshotWorkspace>>,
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
            Act::Opened { socket } => rig.open(socket),
            Act::Closed {
                socket,
                code,
                reason,
            } => rig.close(socket, Some(code), &reason),
            Act::Say { socket, mut text } => {
                // From the last one, because the first is also the start of the tenth.
                for (number, id) in self.requests.iter().enumerate().rev() {
                    text = text.replace(&format!("request-{number}"), id);
                }
                rig.receive(socket, Frame::Text(text));
            }
        }
    }

    fn sent(&mut self) -> Vec<Value> {
        let sent = std::mem::take(&mut self.rig.sent).into_iter();
        let requests = sent.filter(|(_, message)| message["type"] == "session");
        requests
            .map(|(_, mut message)| {
                let mut request = message["message"].take();
                let id = request.as_object_mut().unwrap().remove("requestId");
                self.requests.push(id.unwrap().as_str().unwrap().to_owned());
                request
            })
            .collect()
    }
}

fn known(shown: &Shown) -> Known {
    let sorted = |mut lines: Vec<String>| {
        lines.sort();
        lines.join(" ")
    };
    let workspaces = &shown.workspaces;
    Known {
        agents: sorted(shown.agents.iter().map(agent).collect()),
        workspaces: sorted(workspaces.iter().map(workspace).collect()),
        projects: sorted(workspaces.projects().map(project).collect()),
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

fn compare(stories: &str) {
    let mut failed = String::new();
    let mut failures = 0;
    for story in stories.lines() {
        let story: Story = serde_json::from_str(story).unwrap();
        let mut settings = settings();
        settings.checks_regularly = false;
        let mut player = Player {
            rig: Rig::new(settings),
            requests: vec![],
            intents: vec![],
            hidden: HashMap::new(),
        };
        player.rig.pong_by_default(Pong::After(ms(0)));
        for (number, step) in story.steps.into_iter().enumerate() {
            let act = format!("{:.200}", format!("{:?}", step.act));
            player.act(step.act);
            player.rig.advance(1);
            let sent = player.sent();
            let known = known(player.rig.directory.shown());
            let progress = match &player.rig.directory.shown().agents_progress {
                // The original only says what the last refresh came to.
                Progress::Waiting => &step.progress,
                Progress::Loading => "loading",
                Progress::Ready => "ready",
                Progress::Failed(_) => "failed",
            };
            if sent != step.sent || known != step.known || progress != step.progress {
                failures += 1;
                if failures <= 3 {
                    let list = |all: &[Value]| {
                        all.iter()
                            .map(|one| format!("\n    {one}"))
                            .collect::<String>()
                    };
                    writeln!(
                        failed,
                        "story {}, step {number}: {act}\n  original {:?} {}{}\n  port     {known:?} {progress}{}",
                        story.seed, step.known, step.progress, list(&step.sent), list(&sent),
                    )
                    .unwrap();
                }
                break;
            }
        }
    }
    assert_eq!(failures, 0, "stories went another way\n{failed}");
}
