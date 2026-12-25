//! Lives through random stories that Paseo's own client lived through, and has to do the same.
//!
//! `clients/compare/record.mjs` made them. `PASEO_STORIES` names another file of them.

use std::collections::BTreeMap;
use std::fmt::Write;

use paseo_client::connection::{Effect, MeasurementId, QuestionId, State, SubscriptionId};
use paseo_client::frames::Frame;

use paseo_client::hello::Password;
use paseo_client::questions::{Failure, Question};
use paseo_client::time::Moment;
use paseo_protocol::{HostsListRequest, HostsListRequestType, SessionOutboundMessage};
use serde::Deserialize;
use serde_json::Value;

use crate::support::{Did, Pong, Rig, ms, settings};

#[derive(Deserialize)]
struct Story {
    seed: u64,
    heartbeat: bool,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    act: Act,
    /// What the original did: the time, and then either a socket and what happened to it, or what
    /// the client told its user.
    did: Vec<String>,
    error: Option<String>,
    rtt: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case")]
enum Act {
    Wait {
        time: u64,
    },
    Sleep {
        time: u64,
    },
    Connect,
    Look,
    Pause,
    Resume,
    End,
    Ask,
    Subscribe,
    Unsubscribe {
        number: usize,
    },
    Measure {
        time: u64,
    },
    Opened {
        socket: usize,
    },
    Closed {
        socket: usize,
        code: u16,
        reason: String,
    },
    Failed {
        socket: usize,
        reason: String,
    },
    Say {
        socket: usize,
        text: String,
    },
}

struct Player {
    rig: Rig,
    /// How many calls wait to be connected.
    connecting: usize,
    questions: Vec<QuestionId>,
    subscriptions: Vec<SubscriptionId>,
    measurements: BTreeMap<usize, MeasurementId>,
    requests: Vec<String>,
}

impl Player {
    fn act(&mut self, act: &Act) {
        let rig = &mut self.rig;
        match act {
            Act::Wait { time } => rig.advance(*time),
            Act::Sleep { time } => rig.sleep(*time),
            Act::Connect => {
                self.connecting += 1;
                rig.connect();
            }
            Act::Look => rig.came_to_front(),
            Act::Pause => rig.connection.set_reconnects(false),
            Act::Resume => rig.connection.set_reconnects(true),
            Act::End => rig.does(|connection, _| connection.close()),
            Act::Ask => {
                let questions = &mut self.questions;
                rig.does(|connection, now| questions.push(connection.ask(now, question(None))));
            }
            Act::Subscribe => {
                let subscriptions = &mut self.subscriptions;
                rig.does(|connection, now| {
                    subscriptions.push(connection.subscribe(now, question(Some(true))));
                });
            }
            Act::Unsubscribe { number } => {
                let id = self.subscriptions[*number];
                rig.does(|connection, now| connection.unsubscribe(now, id));
            }
            Act::Measure { time } => {
                let (time, number) = (ms(*time), self.measurements.len());
                let measurements = &mut self.measurements;
                rig.does(|connection, now| {
                    measurements.insert(number, connection.measure(now, time).unwrap());
                });
            }
            Act::Opened { socket } => rig.open(*socket),
            Act::Closed {
                socket,
                code,
                reason,
            } => rig.close(*socket, Some(*code), reason),
            Act::Failed { socket, reason } => rig.fail(*socket, Some(reason)),
            Act::Say { socket, text } => {
                let mut text = text.clone();
                // From the last one, because the first is also the start of the tenth.
                for (number, id) in self.requests.iter().enumerate().rev() {
                    text = text.replace(&format!("request-{number}"), id);
                }
                rig.receive(*socket, Frame::Text(text));
            }
        }
    }

    /// What happened, in the words of the recording.
    fn tell(&mut self) -> Vec<String> {
        let mut lines = vec![];
        for (at, did) in std::mem::take(&mut self.rig.did) {
            let times = match did {
                Did::Effect(Effect::Settled(_)) => std::mem::take(&mut self.connecting),
                _ => 1,
            };
            if let Some(line) = self.line(at, did) {
                let line = format!("{} {line}", at.steady.as_millis());
                lines.extend(std::iter::repeat_n(line, times));
            }
        }
        lines
    }

    fn line(&mut self, at: Moment, did: Did) -> Option<String> {
        let result = |name: String, result: Result<String, Failure>| match result {
            Ok(value) => format!("{name} {value}"),
            Err(failure) => format!("{name} failed: {failure}"),
        };
        Some(match did {
            Did::Open(socket) => format!("{socket} open"),
            Did::Close(socket, reason) => format!("{socket} close {reason}"),
            Did::Send(socket, message) => {
                let mut line = format!("{socket} send ");
                if message["type"] == "session" {
                    let message = &message["message"];
                    let id = message["requestId"].as_str().unwrap().to_owned();
                    let kind = message["type"].as_str().unwrap();
                    write!(line, "{kind} {}", self.requests.len()).unwrap();
                    self.requests.push(id);
                    if let Some(name) = message["subscriptionId"].as_str() {
                        write!(line, " {name}").unwrap();
                    }
                } else {
                    line += message["type"].as_str().unwrap();
                }
                line
            }
            Did::Effect(effect) => match effect {
                Effect::State(State::Connecting { failures }) => {
                    format!("state connecting {failures}")
                }
                Effect::State(State::Connected) => "state connected".into(),
                Effect::State(State::Closed) => "state disposed".into(),
                Effect::State(State::Disconnected { reason, retry_at }) => {
                    let wait = retry_at.map(|retry| (retry - at.wall).as_millis());
                    let wait = wait.map_or("for good".into(), |wait| wait.to_string());
                    format!("state disconnected {wait}: {}", reason.unwrap())
                }
                Effect::Settled(settled) => result("connect".into(), settled.map(|()| "ok".into())),
                Effect::Answer(id, answer) => {
                    let number = self.questions.iter().position(|one| *one == id);
                    result(format!("answer {}", number?), answer.map(|_| "ok".into()))
                }
                Effect::Measured(id, took) => {
                    let mut all = self.measurements.iter();
                    let (number, _) = all.find(|(_, one)| **one == id)?;
                    let took = took.map(|took| took.as_millis().to_string());
                    result(format!("measure {number}"), took)
                }
                Effect::Snapshot(id, message) => {
                    let SessionOutboundMessage::HostsListResponse(answer) = &*message else {
                        panic!("{message:?}");
                    };
                    let name = answer.payload.subscription_id.as_ref()?;
                    format!("subscription {} starts {name}", self.number(id))
                }
                Effect::Update(id, message) => {
                    let SessionOutboundMessage::HostsChanged(change) = &*message else {
                        panic!("{message:?}");
                    };
                    let name = &change.payload.subscription_id;
                    format!("subscription {} update {name}", self.number(id))
                }
                Effect::Refused(id, _) => format!("subscription {} ends", self.number(id)),
                _ => return None,
            },
        })
    }

    fn number(&self, id: SubscriptionId) -> usize {
        self.subscriptions
            .iter()
            .position(|one| *one == id)
            .unwrap()
    }
}

fn question(observe: Option<bool>) -> Question {
    HostsListRequest {
        r#type: HostsListRequestType::HostsListRequest,
        request_id: String::new(),
        observe,
    }
    .into()
}

/// The order counts for what a socket gets. Promises settle a little later than the original's
/// other news, so there it does not.
fn sorted(mut lines: Vec<String>) -> (Vec<String>, Vec<String>) {
    for line in &mut lines {
        *line = line.replace("Daemon client is disposed", "Daemon client closed");
    }
    let is_socket = |line: &String| {
        let after_time = line.split(' ').nth(1).unwrap();
        after_time.parse::<usize>().is_ok()
    };
    let (sockets, mut news): (Vec<_>, Vec<_>) = lines.into_iter().partition(is_socket);
    news.sort();
    (sockets, news)
}

#[test]
fn it_does_what_the_original_did() {
    let file = std::env::var("PASEO_STORIES")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/original.jsonl").into());
    let stories = std::fs::read_to_string(file).unwrap();
    let mut failed = String::new();
    let mut failures = 0;
    for story in stories.lines().skip(1) {
        let story: Story = serde_json::from_str(story).unwrap();
        let mut settings = settings();
        settings.checks_regularly = story.heartbeat;
        let mut player = Player {
            rig: Rig::new(settings),
            connecting: 0,
            questions: vec![],
            subscriptions: vec![],
            measurements: BTreeMap::new(),
            requests: vec![],
        };
        player.rig.pong_by_default(Pong::Never);
        for (number, step) in story.steps.into_iter().enumerate() {
            player.act(&step.act);
            let (mut did, mut expected) = (player.tell(), step.did);
            if matches!(step.act, Act::End) {
                // The original forgets a measurement if it also waits to end a subscription.
                did.retain(|line| !line.contains("measure"));
                expected.retain(|line| !line.contains("measure"));
            }
            let (did, expected) = (sorted(did), sorted(expected));
            let connection = &player.rig.connection;
            let error = connection.last_error().map(String::from);
            let rtt = connection.round_trip().map(|took| took.as_millis());
            let same = did == expected && error == step.error && rtt == step.rtt.map(u128::from);
            if !same {
                failures += 1;
                if failures <= 5 {
                    writeln!(
                        failed,
                        "story {}, step {number}: {:?}\n  original {expected:?} {:?} {:?}\n  port     {did:?} {error:?} {rtt:?}",
                        story.seed, step.act, step.error, step.rtt,
                    )
                    .unwrap();
                }
                break;
            }
        }
    }
    assert_eq!(failures, 0, "stories went another way\n{failed}");
}

#[test]
fn it_greets_as_the_original_does() {
    let stories = include_str!("../original.jsonl");
    let expected: Value = serde_json::from_str(stories.lines().next().unwrap()).unwrap();
    let mut settings = settings();
    settings.introduction.password = Password::new("secret".into());
    settings.introduction.app_version = Some("0.22.4".into());
    let mut rig = Rig::new(settings);
    rig.connect();
    rig.open(0);
    assert_eq!(rig.sent[0].1, expected);
}

#[test]
fn the_stories_cover_what_matters() {
    let stories = include_str!("../original.jsonl");
    for event in [
        "Liveness check timed out",
        "Stale connection attempt",
        "Subscription request failed",
        "Subscription release failed",
        "No response to",
        "Connection refused",
        "Response validation failed",
    ] {
        assert!(stories.contains(event), "{event}");
    }
}
