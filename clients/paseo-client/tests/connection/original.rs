//! Lives through random stories that Paseo's own client lived through, and has to do the same.
//!
//! `clients/compare/record.mjs` made them.

use std::collections::BTreeMap;
use std::fmt::Write;

use paseo_client::connection::{Effect, MeasurementId, QuestionId, State, SubscriptionId};
use paseo_client::files::{self, Read, ReadFile};
use paseo_client::frames::Frame;
use paseo_client::hello::Password;
use paseo_client::questions::{Failure, Question};
use paseo_client::synced::{AgentQueue, Collection, Overlay, OverlayId, Shown, Status, WatchId};
use paseo_client::time::Moment;
use paseo_protocol::{
    AgentQueueSyncResponseMessagePayloadSnapshotMeta as Held, HostsListRequest,
    HostsListRequestType, QueuedAgentMessagePayload, QueuedAgentMessagePayloadState,
    QueuedMessageSender, QueuedMessageSenderUser, QueuedMessageSenderUserKind,
    SessionOutboundMessage,
};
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
    Follow {
        agent: String,
    },
    Unfollow {
        number: usize,
    },
    Retry {
        agent: String,
    },
    Read {
        number: usize,
        agent: String,
    },
    Overlay {
        agent: String,
        adds: bool,
        id: String,
        settles: bool,
    },
    Agree {
        number: usize,
    },
    Undo {
        number: usize,
    },
    ReadFile {
        path: String,
        at_most: Option<u32>,
        patience: Option<u64>,
        unless: Option<String>,
        number: usize,
    },
    ListFolder {
        path: String,
        number: usize,
    },
    Bytes {
        socket: usize,
        kind: u8,
        request: String,
        content: String,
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
    files: BTreeMap<QuestionId, usize>,
    folders: BTreeMap<QuestionId, usize>,
    subscriptions: Vec<SubscriptionId>,
    measurements: BTreeMap<usize, MeasurementId>,
    requests: Vec<String>,
    watches: Vec<WatchId>,
    overlays: Vec<(AgentQueue, OverlayId)>,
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
            Act::Follow { agent } => {
                let name = format!("list {}", self.watches.len());
                let (told, mut last) = (rig.told.clone(), String::new());
                let watcher = move |shown: &Shown<AgentQueue>| {
                    let line = format!("{name} {}", describe(shown));
                    if line != last {
                        told.lock().unwrap().push(line.clone());
                        last = line;
                    }
                };
                let watches = &mut self.watches;
                rig.does_with_lists(|lists, connection, now| {
                    watches.push(lists.watch(now, connection, queue(agent), watcher));
                });
            }
            Act::Unfollow { number } => {
                let id = self.watches[*number];
                rig.does_with_lists(|lists, connection, now| lists.unwatch(now, connection, id));
            }
            Act::Retry { agent } => {
                rig.does_with_lists(|lists, connection, now| {
                    lists.retry(now, connection, queue(agent));
                });
            }
            Act::Read { number, agent } => {
                let (told, number) = (rig.told.clone(), *number);
                rig.does_with_lists(|lists, connection, now| {
                    lists.read(now, connection, queue(agent), move |result| {
                        let result = result.map_or("failed".into(), |list| items(&list));
                        told.lock().unwrap().push(format!("read {number} {result}"));
                    });
                });
            }
            Act::Overlay {
                agent,
                adds,
                id,
                settles,
            } => {
                let (queue, overlays) = (queue(agent), &mut self.overlays);
                let overlay = overlay(*adds, id, *settles);
                rig.does_with_lists(|lists, connection, now| {
                    let id = lists.overlay(now, connection, queue.clone(), overlay);
                    overlays.push((queue, id));
                });
            }
            Act::Agree { number } => {
                let (queue, id) = self.overlays[*number].clone();
                rig.does_with_lists(|lists, connection, now| {
                    lists.agreed(now, connection, queue, id);
                });
            }
            Act::Undo { number } => {
                let (queue, id) = self.overlays[*number].clone();
                rig.does_with_lists(|lists, connection, now| {
                    lists.undo(now, connection, queue, id);
                });
            }
            Act::ReadFile {
                path,
                at_most,
                patience,
                unless,
                number,
            } => {
                let mut wanted = ReadFile::new("/repo", path);
                wanted.at_most = *at_most;
                wanted.unless.clone_from(unless);
                match patience {
                    Some(0) => wanted.patience = None,
                    Some(patience) => wanted.patience = Some(ms(*patience)),
                    None => {}
                }
                let files = &mut self.files;
                rig.does(|connection, now| {
                    files.insert(connection.read_file(now, wanted), *number);
                });
            }
            Act::ListFolder { path, number } => {
                let folders = &mut self.folders;
                rig.does(|connection, now| {
                    folders.insert(connection.ask(now, files::list("/repo", path)), *number);
                });
            }
            Act::Bytes {
                socket,
                kind,
                request,
                content,
            } => {
                let number = request.strip_prefix("request-");
                let known = number.map(|number| &self.requests[number.parse::<usize>().unwrap()]);
                let request = known.unwrap_or(request);
                let mut bytes = vec![*kind, u8::try_from(request.len()).unwrap()];
                bytes.extend(request.as_bytes());
                if *kind == 0x10 {
                    bytes.extend(u16::try_from(content.len()).unwrap().to_be_bytes());
                }
                bytes.extend(content.as_bytes());
                rig.receive(*socket, Frame::Binary(bytes));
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
                    for name in ["path", "mode", "acceptBinary", "maxBytes", "ifRevision"] {
                        match &message[name] {
                            Value::Null => {}
                            Value::Bool(_) => line += " bytes",
                            Value::String(text) => write!(line, " {text}").unwrap(),
                            other => write!(line, " {other}").unwrap(),
                        }
                    }
                    if let Some(name) = message["subscriptionId"].as_str() {
                        write!(line, " {name}").unwrap();
                    }
                    if let Some(agent) = message["args"]["agentId"].as_str() {
                        write!(line, " {agent}").unwrap();
                    }
                    if message.get("subscribe").is_some() {
                        line += " subscribes";
                    }
                    if let Some(sync) = message.get("sync") {
                        let epoch = sync["epoch"].as_str().unwrap();
                        write!(line, " {epoch}/{}", sync["afterSeq"]).unwrap();
                    }
                } else {
                    line += message["type"].as_str().unwrap();
                }
                line
            }
            Did::Told(line) => line,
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
                Effect::File(id, read) => result(
                    format!("file {}", self.files[&id]),
                    read.map(|read| file(&read)),
                ),
                Effect::Answer(id, answer) if self.folders.contains_key(&id) => {
                    let listed = answer.and_then(|answer| match &*answer {
                        SessionOutboundMessage::FileExplorerResponse(answer) => {
                            files::listed(&answer.payload)
                        }
                        other => panic!("{other:?}"),
                    });
                    let name = format!("folder {}", self.folders[&id]);
                    result(name, listed.map(|listed| folder(&listed)))
                }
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

fn file(read: &Read) -> String {
    let (status, about, bytes) = match read {
        Read::File(file) => {
            let bytes: Vec<_> = file.bytes.iter().map(u8::to_string).collect();
            ("modified", &file.about, bytes.join(","))
        }
        Read::Same(about) => ("not_modified", about, "nothing".into()),
    };
    let kind = format!("{:?}", about.kind).to_lowercase();
    let or_none = |text: &str| if text.is_empty() { "-" } else { text }.to_owned();
    let revision = or_none(about.revision.as_deref().unwrap_or_default());
    let (mime, size, path) = (&about.mime, about.size, &about.path);
    let modified_at = or_none(&about.modified_at);
    format!("{status} {kind} {mime} {size} {path} {modified_at} {revision} {bytes}")
}

fn folder(folder: &files::Folder) -> String {
    let entries = folder.entries.iter().map(|entry| {
        let kind = format!("{:?}", entry.kind).to_lowercase();
        format!(" {}:{kind}:{}", entry.path, entry.size.0)
    });
    format!("{}{}", folder.path, entries.collect::<String>())
}

fn question(observe: Option<bool>) -> Question {
    HostsListRequest {
        r#type: HostsListRequestType::HostsListRequest,
        request_id: String::new(),
        observe,
    }
    .into()
}

fn queue(agent: &str) -> AgentQueue {
    AgentQueue {
        agent: agent.into(),
    }
}

fn items(list: &Collection<AgentQueue>) -> String {
    let items = list.items().iter();
    let items: Vec<_> = items
        .map(|item| format!("{}:{}", item.id, item.seq))
        .collect();
    format!("{};{}", items.join(","), list.about().held)
}

fn describe(shown: &Shown<AgentQueue>) -> String {
    let status = match shown.status {
        Status::Loading => "loading",
        Status::Stale => "stale",
        Status::Ready => "ready",
        Status::Retrying => "retrying",
        Status::Failed => "error",
    };
    let list = shown
        .list
        .as_ref()
        .map_or("nothing".into(), |list| items(list));
    let failed = if shown.error.is_some() { "failed" } else { "" };
    let pending: Vec<_> = shown.pending.iter().cloned().collect();
    format!("{status} {list} {failed} {}", pending.join(","))
}

/// What an app shows while it adds or removes a message.
fn overlay(adds: bool, id: &str, settles: bool) -> Overlay<AgentQueue> {
    let own = id.to_owned();
    let overlay = if adds {
        Overlay::new(move |list: Option<Collection<AgentQueue>>| {
            let list = list.unwrap_or_else(|| Collection::empty(Held { held: false }));
            if list.get(&own).is_some() {
                return Some(list);
            }
            let last = list.items().iter().map(|item| item.seq).max();
            let message = QueuedAgentMessagePayload {
                id: own.clone(),
                seq: last.unwrap_or(0) + 1,
                enqueued_at: String::new(),
                text: String::new(),
                attachments: None,
                sender: QueuedMessageSender::User(Box::new(QueuedMessageSenderUser {
                    kind: QueuedMessageSenderUserKind::User,
                })),
                held: false,
                state: QueuedAgentMessagePayloadState::Queued,
                provider_switch: None,
            };
            Some(list.with(|items, about| {
                items.push(message);
                about.held = false;
            }))
        })
        .key(id)
    } else {
        Overlay::new(move |list: Option<Collection<AgentQueue>>| {
            Some(list?.with(|items, _| items.retain(|item| item.id != own)))
        })
    };
    if !settles {
        return overlay;
    }
    let id = id.to_owned();
    overlay.settled(move |list| list.get(&id).is_some() == adds)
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
    // Pings and lists have clocks of their own, so at the same moment either can come first.
    let is_ping = |line: &String| line.ends_with(" send ping");
    let (sockets, mut news): (Vec<_>, Vec<_>) = lines
        .into_iter()
        .partition(|line| is_socket(line) && !is_ping(line));
    news.sort();
    (sockets, news)
}

#[test]
fn it_does_what_the_original_did() {
    compare(include_str!("../original.jsonl"));
}

#[test]
fn lists_do_what_the_original_did() {
    compare(include_str!("../original-lists.jsonl"));
}

#[test]
fn files_are_read_as_the_original_did() {
    compare(include_str!("../original-files.jsonl"));
}

#[test]
#[ignore = "clients/compare/check.mjs records new stories for it"]
fn new_stories_go_the_same_way() {
    let file = std::env::var("PASEO_STORIES").unwrap();
    compare(&std::fs::read_to_string(file).unwrap());
}

fn compare(stories: &str) {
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
            files: BTreeMap::new(),
            folders: BTreeMap::new(),
            subscriptions: vec![],
            measurements: BTreeMap::new(),
            requests: vec![],
            watches: vec![],
            overlays: vec![],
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
                if failures <= 3 {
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
