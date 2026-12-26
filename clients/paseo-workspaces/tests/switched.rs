//! Switches between random workspaces, which has to do what the original app does.
//!
//! `clients/compare/record-switcher.mjs` made them.

use std::collections::BTreeSet;
use std::time::Duration;

use paseo_client::chat::Time;
use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceProjectDescriptorPayload};
use paseo_workspaces::switcher::{
    Candidate, DELAY, Direction, Stays, Switcher, can_switch_to, candidates,
};
use paseo_workspaces::{Abilities, Activities, Catalog, Host, HostId, Recent, Told, WorkspaceKey};
use serde::Deserialize;
use serde_json::{Map, Value, json};

#[derive(Deserialize)]
struct Story {
    seed: u64,
    hosts: Vec<HostSaid>,
    /// Which workspaces were open last, as the original finds it when it starts.
    kept: Option<String>,
    begun: Begun,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Begun {
    recent: Vec<String>,
    stored: Option<String>,
}

#[derive(Deserialize)]
struct HostSaid {
    id: String,
    projects: Vec<WorkspaceProjectDescriptorPayload>,
    workspaces: Vec<CreationSnapshotWorkspace>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    does: Does,
    opened: Option<Opened>,
    /// What is new.
    after: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "does",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Does {
    Cycle {
        delta: i8,
        is_held: bool,
        current: Option<String>,
        result: bool,
    },
    Show {
        current: Option<String>,
    },
    Wait {
        time: u64,
    },
    LetGo,
    Step {
        delta: i8,
    },
    ChooseSelected,
    Choose {
        place: usize,
    },
    Cancel,
    Visit {
        visited: Visited,
    },
    Tell {
        host: usize,
        workspaces: Vec<CreationSnapshotWorkspace>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Visited {
    server_id: String,
    workspace_id: String,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Opened {
    key: String,
    is_there: bool,
}

fn key(text: &str) -> WorkspaceKey {
    let (host, id) = text.split_once(':').unwrap();
    WorkspaceKey {
        host: HostId(host.into()),
        id: id.into(),
    }
}

const fn direction(delta: i8) -> Direction {
    if delta > 0 {
        Direction::Next
    } else {
        Direction::Previous
    }
}

fn texts(recent: &Recent) -> Vec<String> {
    recent.iter().map(ToString::to_string).collect()
}

struct Play {
    hosts: Vec<HostSaid>,
    ids: Vec<HostId>,
    activities: Activities,
    labels: Catalog,
    nothing: BTreeSet<String>,
    recent: Recent,
    switcher: Switcher,
    /// How long the key has been held.
    held: Duration,
}

impl Play {
    fn hosts(&self) -> Vec<Host<'_>> {
        let hosts = self.hosts.iter().zip(&self.ids);
        let hosts = hosts.map(|(host, id)| Host {
            id,
            told: Some(Told {
                projects: host.projects.iter().collect(),
                workspaces: host.workspaces.iter().collect(),
            }),
            activities: &self.activities,
            is_connected: true,
            has_times: true,
            adds_workspaces: true,
            adds_loose_workspaces: true,
            can: Abilities::default(),
            name: "",
            labels: &self.labels,
            archiving: &self.nothing,
            removing: &self.nothing,
        });
        hosts.collect()
    }

    fn candidates(&self, current: Option<&WorkspaceKey>) -> Vec<Candidate> {
        candidates(&self.hosts(), &self.recent, current)
    }

    fn act(&mut self, does: Does) -> Option<WorkspaceKey> {
        match does {
            Does::Cycle {
                delta,
                is_held,
                current,
                result,
            } => {
                let was_open = self.switcher.open().is_some();
                let current = current.as_deref().map(key);
                let all = self.candidates(current.as_ref());
                let stays = match is_held {
                    true => Stays::WhileHeld,
                    false => Stays::UntilChosen,
                };
                let own = &mut self.switcher;
                let has_any = own.cycle(direction(delta), stays, current.as_ref(), || all);
                assert_eq!(has_any, result);
                if !was_open {
                    self.held = Duration::ZERO;
                }
            }
            Does::Show { current } => {
                let current = current.as_deref().map(key);
                let all = self.candidates(current.as_ref());
                self.switcher.show_until_chosen(current.as_ref(), all);
            }
            Does::Wait { time } => {
                self.held += Duration::from_millis(time);
                if self.held >= DELAY {
                    self.switcher.show();
                }
            }
            Does::LetGo => return self.switcher.let_go(),
            Does::Step { delta } => self.switcher.step(direction(delta)),
            Does::ChooseSelected => return self.switcher.choose_selected(),
            Does::Choose { place } => return self.switcher.choose(place),
            Does::Cancel => self.switcher.cancel(),
            Does::Visit { visited } => {
                let before = self.recent.clone();
                let is_new = self.recent.visit(&WorkspaceKey {
                    host: HostId(visited.server_id),
                    id: visited.workspace_id,
                });
                assert_eq!(is_new, self.recent != before);
            }
            Does::Tell { host, workspaces } => self.hosts[host].workspaces = workspaces,
        }
        None
    }

    fn now(&self) -> Value {
        let open = self.switcher.open();
        let items = open.map(|open| {
            let items = open.candidates.iter().map(|own| {
                json!({
                    "key": own.workspace.key.to_string(), "title": own.title,
                    "project": own.project, "used": own.used.map(|Time(time)| time),
                })
            });
            items.collect::<Vec<_>>()
        });
        json!({
            "phase": match open {
                None => "idle",
                Some(open) if open.is_shown => "visible",
                Some(_) => "pending",
            },
            // It means nothing while it is closed.
            "isHeld": open.is_none_or(|open| open.stays == Stays::WhileHeld),
            "selected": open.map_or(0, |open| open.selected), "items": items.unwrap_or_default(),
            "recent": texts(&self.recent),
        })
    }
}

fn play_all(stories: &str) {
    let mut opened = 0;
    for story in stories.lines() {
        let story: Story = serde_json::from_str(story).unwrap();
        let recent = story.kept.as_deref().and_then(Recent::read);
        let is_wrong = story.kept.is_some() && recent.is_none();
        assert_eq!(is_wrong, story.kept != story.begun.stored);
        let mut play = Play {
            ids: story
                .hosts
                .iter()
                .map(|host| HostId(host.id.clone()))
                .collect(),
            hosts: story.hosts,
            activities: Activities::default(),
            labels: Catalog::default(),
            nothing: BTreeSet::new(),
            recent: recent.unwrap_or_default(),
            switcher: Switcher::default(),
            held: Duration::ZERO,
        };
        assert_eq!(texts(&play.recent), story.begun.recent, "{}", story.seed);
        let mut theirs = Map::new();
        for (at, step) in story.steps.into_iter().enumerate() {
            let place = format!("{}/{at} {:?}", story.seed, step.does);
            let is_visit = matches!(step.does, Does::Visit { .. });
            let ours = play.act(step.does);
            let ours = ours.map(|key| Opened {
                is_there: can_switch_to(&play.hosts(), &key),
                key: key.to_string(),
            });
            opened += u32::from(ours.is_some());
            assert_eq!(ours, step.opened, "{place}");
            theirs.extend(step.after);
            let mut expected = theirs.clone();
            let stored = expected.remove("stored");
            assert_eq!(play.now(), Value::Object(expected), "{place}");
            if is_visit && play.recent.iter().next().is_some() {
                let stored = stored.as_ref().and_then(Value::as_str);
                let stored = stored.and_then(Recent::read);
                assert_eq!(stored.as_ref(), Some(&play.recent), "{place}");
                assert_eq!(Recent::read(&play.recent.written()), stored, "{place}");
            }
        }
    }
    assert!(opened > 0);
}

#[test]
fn switches_as_the_original_does() {
    play_all(include_str!("original-switches.jsonl"));
}

/// `PASEO_SWITCHES=<file from record-switcher.mjs> cargo test -p paseo-workspaces -- --ignored`
#[test]
#[ignore = "needs a recording"]
fn switches_as_the_original_does_in_more_stories() {
    play_all(&std::fs::read_to_string(std::env::var("PASEO_SWITCHES").unwrap()).unwrap());
}
