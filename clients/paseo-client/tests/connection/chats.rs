//! Lives through random stories that the original app lived through, and has to ask for the same
//! and show the same of every chat.
//!
//! `clients/compare/record-following.mjs` made them.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;

use paseo_client::chat::{Content, Place, Row, ToolStatus};
use paseo_client::chats::{Load, OpenChat, Status};
use paseo_client::directory::Turn;
use paseo_client::frames::Frame;
use paseo_client::prompts::Draft;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::support::{Disk, Pong, Requests, Rig, ms, settings};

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
    /// The chats that looked different after it.
    chats: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case")]
enum Act {
    Wait {
        time: u64,
    },
    Connect,
    /// What the app reads from the disk is there.
    Disk,
    /// The app ends and starts again.
    Restart,
    Show {
        viewer: String,
        agents: Vec<String>,
    },
    KeepOpen {
        agents: Vec<String>,
    },
    SetInFront {
        is_in_front: bool,
    },
    Retry {
        agent: String,
    },
    LoadOlder {
        agent: String,
    },
    Jump {
        agent: String,
        epoch: String,
        seq: i64,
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

fn act(rig: &mut Rig, requests: &Requests, act: Act) {
    match act {
        Act::Wait { time } => rig.advance(time),
        Act::Connect => rig.connect(),
        Act::Disk => rig.read_disk(),
        Act::Restart => {
            let disk = rig.take_disk().unwrap();
            *rig = start(Some(disk));
        }
        Act::Show { viewer, agents } => {
            rig.does_with_chats(|chats, around| chats.show(around, &viewer, agents));
        }
        Act::KeepOpen { agents } => rig.does_with_chats(|chats, around| {
            chats.keep_open(around, &agents.into_iter().collect());
        }),
        Act::SetInFront { is_in_front } => {
            rig.does_with_chats(|chats, around| chats.set_in_front(around, is_in_front));
        }
        Act::Retry { agent } => rig.does_with_chats(|chats, around| chats.retry(around, &agent)),
        Act::LoadOlder { agent } => rig.does_with_chats(|chats, around| {
            chats.load_older(around, &agent);
        }),
        Act::Jump { agent, epoch, seq } => rig.does_with_chats(|chats, around| {
            let epoch = epoch.into();
            chats.jump(around, &agent, Place { epoch, seq });
        }),
        Act::Opened { socket } => rig.open(socket),
        Act::Closed {
            socket,
            code,
            reason,
        } => rig.close(socket, Some(code), &reason),
        Act::Say { socket, text } => rig.receive(socket, Frame::Text(requests.name_in(text))),
    }
}

fn start(disk: Option<Disk>) -> Rig {
    let mut settings = settings();
    settings.checks_regularly = false;
    let mut rig = match disk {
        Some(disk) => Rig::with_disk(settings, disk),
        None => Rig::new(settings),
    };
    rig.pong_by_default(Pong::After(ms(0)));
    rig.does_with_directory(|directory, connection, now| {
        directory.set_wanted(now, connection, true);
    });
    rig
}

/// What an app shows of a chat, in the words of the recording.
fn describe(rig: &Rig, agent: &str) -> String {
    let nothing = OpenChat::default();
    let open = rig.chats.get(agent).map_or(&nothing, |open| &**open);
    let status = match rig.chats.status(&rig.connection, agent) {
        Status::Ready => "ready".into(),
        Status::Checking => "checking".into(),
        Status::Reattaching => "reattaching".into(),
        Status::Pending => "pending".into(),
        Status::Retrying(None) => "retrying".into(),
        Status::Retrying(Some(failure)) => format!("retrying {failure}"),
        Status::Failed(failure) => format!("error {failure}"),
    };
    let range = open.chat.coverage.as_ref().filter(|_| open.is_synced);
    let range = range.map(|own| {
        let islands: Vec<_> = (own.islands.iter())
            .map(|one| format!("{}-{}", one.start, one.end))
            .collect();
        format!(
            "{} {}-{} {}",
            own.epoch,
            own.start,
            own.end,
            islands.join(",")
        )
    });
    let of_agent = match rig.directory.shown().agents.get(agent).map(|one| &one.turn) {
        Some(Turn::Open(turn)) => Some(turn),
        _ => None,
    };
    let turn = of_agent.or(open.unsettled.as_ref()).map(|turn| {
        let started = turn.started.map(|time| time.0.to_string());
        let id = turn.id.as_deref().unwrap_or_default();
        format!("{id}@{}", started.unwrap_or_default())
    });
    let is = |fact: bool, word: &'static str| if fact { word } else { "" };
    let rows = |rows: &[Arc<Row>]| rows.iter().map(row).collect::<Vec<_>>().join(" ");
    [
        &*status,
        if open.is_synced { "synced" } else { "new" },
        &range.unwrap_or_default(),
        &format!(
            "{} {}",
            is(open.is_synced && open.has_older, "older"),
            is(open.is_synced && open.has_newer, "newer")
        ),
        is(open.older == Load::Loading, "loading"),
        &turn.unwrap_or_default(),
        &format!("{} tasks", open.tasks.len()),
        &rows(&open.chat.rows.settled),
        &rows(&open.chat.rows.live),
    ]
    .join(" | ")
}

fn row(row: &Arc<Row>) -> String {
    let length = |text: &str| text.encode_utf16().count().to_string();
    let (kind, text, state) = match &row.content {
        Content::Prompt(own) => ("user_message", length(&own.text), ""),
        Content::Reply(own) => ("assistant_message", length(&own.text), ""),
        Content::Thought(own) => {
            let state = if own.is_streaming { "true" } else { "false" };
            ("thought", length(&own.text), state)
        }
        Content::ToolCall(call) => {
            let state = match call.status {
                ToolStatus::Running => "running",
                ToolStatus::Completed => "completed",
                ToolStatus::Canceled => "canceled",
                ToolStatus::Failed(_) => "failed",
            };
            ("tool_call", String::new(), state)
        }
        Content::Tasks(_) => ("todo_list", String::new(), ""),
        Content::Notice(_) => ("notification", String::new(), ""),
        Content::Compaction(own) => {
            let state = if own.is_done { "completed" } else { "loading" };
            ("compaction", String::new(), state)
        }
        Content::ProviderSwitch(_) => ("provider_switch", String::new(), ""),
        Content::Plugin(_) => ("plugin", String::new(), ""),
    };
    let mut parts = vec![kind.to_owned(), row.id.to_string()];
    if let Some(at) = &row.position {
        parts.extend([at.start.to_string(), at.seq.to_string()]);
    }
    parts.extend([text, state.into()]);
    parts.join("/")
}

#[test]
fn it_shows_the_chats_that_the_original_showed() {
    compare(include_str!("../original-following.jsonl"));
}

#[test]
fn it_shows_what_the_original_kept() {
    compare(include_str!("../original-kept.jsonl"));
}

#[test]
#[ignore = "clients/compare/record-following.mjs records new stories for it"]
fn new_chats_go_the_same_way() {
    let file = std::env::var("PASEO_STORIES").unwrap();
    compare(&std::fs::read_to_string(file).unwrap());
}

fn compare(stories: &str) {
    let mut failed = String::new();
    let mut failures = 0;
    for story in stories.lines() {
        let story: Story = serde_json::from_str(story).unwrap();
        let has_disk = story
            .steps
            .iter()
            .any(|step| matches!(step.act, Act::Disk | Act::Restart));
        let mut rig = start(has_disk.then(Disk::default));
        let mut requests = Requests::default();
        let mut chats = BTreeMap::new();
        for (number, step) in story.steps.into_iter().enumerate() {
            let what = format!("{:.300}", format!("{:?}", step.act));
            act(&mut rig, &requests, step.act);
            rig.advance(1);
            let sent = requests.take(&mut rig);
            chats.extend(step.chats);
            let mut wrong = String::new();
            for (agent, original) in &chats {
                let own = describe(&rig, agent);
                if own != *original {
                    write!(
                        wrong,
                        "\n  {agent}\n    original {original}\n    port     {own}"
                    )
                    .unwrap();
                }
            }
            if sent != step.sent {
                let list = |all: &[Value]| -> String {
                    all.iter().map(|one| format!("\n    {one}")).collect()
                };
                write!(
                    wrong,
                    "\n  original asks{}\n  port asks{}",
                    list(&step.sent),
                    list(&sent)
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

/// The recordings send nothing, so this is told here.
#[test]
fn a_prompt_is_on_its_way_until_the_daemon_has_it() {
    let agent = "a0";
    let mut rig = Rig::connected();
    rig.does_with_chats(|chats, around| {
        chats.show(around, "left", [agent.to_owned()]);
        let hi = Draft {
            text: "hi".into(),
            ..Draft::default()
        };
        for id in ["mine-1", "mine-2", "mine-3"] {
            chats.send(around, agent, id, &hi);
        }
        chats.unsend(agent, "mine-2");
    });
    let request = rig.sent.iter().map(|(_, message)| &message["message"]);
    let mut request =
        request.filter(|one| one["type"] == "agent.timeline.set_subscription.request");
    let request = request.next().expect("a request")["requestId"].clone();
    rig.say(
        0,
        &json!({
            "type": "agent.timeline.set_subscription.response",
            "payload": { "requestId": request, "subscriptionId": "chats", "agentIds": [agent] },
        }),
    );
    let sending = |rig: &Rig| rig.chats.get(agent).unwrap().sending.clone();
    assert_eq!(sending(&rig), ["mine-1", "mine-3"]);

    let item = json!({ "type": "user_message", "text": "hi", "clientMessageId": "mine-1" });
    rig.say(
        0,
        &json!({
            "type": "agent_stream",
            "payload": {
                "subscriptionId": "chats", "agentId": agent, "epoch": "e", "seq": 1,
                "timestamp": "2026-01-01T00:00:09.250Z",
                "event": { "type": "timeline", "provider": "codex", "item": item },
            },
        }),
    );
    assert_eq!(sending(&rig), ["mine-3"]);
    let rows = &rig.chats.get(agent).unwrap().chat.rows;
    assert_eq!(rows.settled.len() + rows.live.len(), 2);
}

/// The daemon answers with an empty page and the reason.
#[test]
fn a_chat_that_can_t_be_read_is_not_an_empty_one() {
    let agent = "a0";
    let mut rig = Rig::connected();
    rig.does_with_chats(|chats, around| {
        chats.show(around, "left", [agent.to_owned()]);
        chats.return_to_end(around, agent);
    });
    let mut asked = rig.sent.iter().map(|(_, message)| &message["message"]);
    let request = asked.find(|one| one["type"] == "fetch_agent_timeline_request");
    let request = request.expect("a request")["requestId"].clone();
    rig.say(
        0,
        &json!({
            "type": "fetch_agent_timeline_response",
            "payload": {
                "requestId": request, "agentId": agent, "agent": null, "direction": "tail",
                "projection": "projected", "epoch": "", "reset": false, "staleCursor": false,
                "gap": false, "window": { "minSeq": 0, "maxSeq": 0, "nextSeq": 0 },
                "startCursor": null, "endCursor": null, "hasOlder": false, "hasNewer": false,
                "entries": [], "error": "No such agent",
            },
        }),
    );
    let open = rig.chats.get(agent).unwrap();
    let Load::Failed(why) = &open.newest else {
        panic!("{:?}", open.newest);
    };
    assert_eq!(why.to_string(), "No such agent");
    assert!(!open.is_synced);
}

#[test]
fn reloading_a_chat_that_can_t_be_read_says_why() {
    let agent = "a0";
    let mut rig = Rig::connected();
    rig.does_with_chats(|chats, around| {
        chats.show(around, "left", [agent.to_owned()]);
        chats.reload(around, agent);
    });
    let mut asked = rig.sent.iter().map(|(_, message)| &message["message"]);
    let request = asked.find(|one| one["type"] == "fetch_agent_timeline_request");
    let request = request.expect("a request")["requestId"].clone();
    rig.say(
        0,
        &json!({
            "type": "fetch_agent_timeline_response",
            "payload": {
                "requestId": request, "agentId": agent, "agent": null, "direction": "tail",
                "projection": "projected", "epoch": "", "reset": false, "staleCursor": false,
                "gap": false, "window": { "minSeq": 0, "maxSeq": 0, "nextSeq": 0 },
                "startCursor": null, "endCursor": null, "hasOlder": false, "hasNewer": false,
                "entries": [], "error": "No such agent",
            },
        }),
    );
    rig.does_with_chats(|chats, _| {
        let (_, end) = chats.take_reloaded().pop().expect("an end");
        assert_eq!(end.unwrap_err().to_string(), "No such agent");
        assert!(!chats.get(agent).is_some_and(|open| open.is_synced));
    });
}

#[test]
fn the_end_of_a_chat_is_asked_for() {
    let agent = "a0";
    let mut rig = Rig::connected();
    rig.does_with_chats(|chats, around| {
        chats.show(around, "left", [agent.to_owned()]);
        chats.return_to_end(around, agent);
    });
    let state = |rig: &Rig| {
        let open = rig.chats.get(agent).unwrap();
        (open.newest.clone(), open.ended_returns)
    };
    assert_eq!(state(&rig), (Load::Loading, 0));
    let mut asked = rig.sent.iter().map(|(_, message)| &message["message"]);
    let request = asked.find(|one| one["type"] == "fetch_agent_timeline_request");
    let request = request.expect("a request").clone();
    assert_eq!(request["direction"], "tail");
    rig.say(
        0,
        &json!({
            "type": "rpc_error",
            "payload": {
                "requestId": request["requestId"], "error": "No such agent",
                "requestType": "fetch_agent_timeline_request",
            },
        }),
    );
    let (newest, ended) = state(&rig);
    assert!(matches!(newest, Load::Failed(_)), "{newest:?}");
    assert_eq!(ended, 1);
}
