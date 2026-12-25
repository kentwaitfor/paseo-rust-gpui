//! Lives through random chats that the original app lived through, and has to show the same rows
//! after every step.
//!
//! `clients/compare/record-chat.mjs` made them.

use std::fmt::Debug;
use std::sync::Arc;

use paseo_client::chat::{
    Chat, Content, Coverage, Image, Level, Live, LiveEvent, Page, PageContext, Place, Row, Running,
    Switched, Time, ToolStatus,
};
use paseo_client::prompts::Draft;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    seed: u64,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    act: Act,
    came: Option<Came>,
    coverage: Option<Value>,
    settled: Change,
    live: Change,
}

#[derive(Deserialize)]
#[serde(tag = "act", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Act {
    Hear {
        event: Value,
        epoch: Option<String>,
        seq: Option<i64>,
        timestamp: String,
        is_synced: bool,
    },
    Take {
        page: Box<Page>,
        is_reload: bool,
        sending: Vec<String>,
        running: Option<RunningTurn>,
    },
    Send {
        id: String,
        text: String,
        time: i64,
        switches: Option<[String; 2]>,
    },
    Unsend {
        id: String,
    },
}

#[derive(Deserialize)]
struct RunningTurn {
    turn: Option<String>,
}

/// What an app has to do after it.
#[derive(Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Came {
    confirmed: Vec<String>,
    missing_after: Option<(String, i64)>,
    has_older: Option<bool>,
    tasks: Option<bool>,
}

/// How many rows stay at the start and at the end, and what is between them.
#[derive(Deserialize)]
struct Change {
    start: usize,
    end: usize,
    rows: Vec<Value>,
}

impl Change {
    fn apply(self, rows: &mut Vec<Value>) {
        let end = rows.len() - self.end;
        rows.splice(self.start..end, self.rows);
    }
}

fn act(chat: &mut Chat, act: Act) -> Option<Came> {
    let place = |place: Place| (place.epoch.to_string(), place.seq);
    match act {
        Act::Hear {
            event,
            epoch,
            seq,
            timestamp,
            is_synced,
        } => {
            let event = match event["retireFromSeq"].as_i64() {
                Some(from) => LiveEvent::Rewind { from },
                None => LiveEvent::Agent(serde_json::from_value(event).unwrap()),
            };
            let live = Live {
                event,
                place: epoch.zip(seq).map(|(epoch, seq)| Place {
                    epoch: epoch.into(),
                    seq,
                }),
                time: Time::parse(&timestamp).unwrap(),
            };
            let heard = chat.hear(&live, is_synced);
            Some(Came {
                confirmed: heard.confirmed,
                missing_after: heard.missing_after.map(place),
                has_older: None,
                tasks: heard.tasks.map(|_| true),
            })
        }
        Act::Take {
            page,
            is_reload,
            sending,
            running,
        } => {
            let running = match &running {
                None => Running::None,
                Some(RunningTurn { turn: None }) => Running::Unnamed,
                Some(RunningTurn { turn: Some(turn) }) => Running::Turn(turn),
            };
            let context = PageContext {
                is_reload,
                sending: &sending,
                running,
            };
            let taken = chat.take(&page, context);
            Some(Came {
                confirmed: taken.confirmed,
                missing_after: taken.missing_after.map(place),
                has_older: taken.has_older,
                tasks: None,
            })
        }
        Act::Send {
            id,
            text,
            time,
            switches,
        } => {
            let switch = switches.map(|[from_provider, to_provider]| {
                let switched = Switched::Asked {
                    from_provider,
                    to_provider,
                    from_model: None,
                    to_model: Some("m".into()),
                };
                Row::asked_switch(&id, switched, Time(time))
            });
            let draft = Draft {
                text,
                ..Draft::default()
            };
            chat.rows.send(Row::sent(&id, &draft, Time(time)), switch);
            None
        }
        Act::Unsend { id } => {
            chat.rows.unsend(&id);
            None
        }
    }
}

/// A row as the recording has it.
fn plain(row: &Arc<Row>) -> Value {
    let (kind, content) = match &row.content {
        Content::Prompt(prompt) => {
            let images = prompt.images.iter().map(|image| match image {
                Image::Uploaded(image) => image,
                Image::Own(_) => panic!("the recording has no pictures from this device"),
            });
            let images: Vec<_> = images.collect();
            let content = json!({
                "text": prompt.text, "clientMessageId": prompt.client_id, "messageId": prompt.message_id,
                "images": (!images.is_empty()).then_some(images),
            });
            ("user_message", content)
        }
        Content::Reply(reply) => {
            let content = json!({ "text": reply.text, "messageId": reply.message_id });
            ("assistant_message", content)
        }
        Content::Thought(thought) => {
            let content = json!({ "text": thought.text, "isStreaming": thought.is_streaming });
            ("thought", content)
        }
        Content::ToolCall(call) => {
            let (status, error) = match &call.status {
                ToolStatus::Running => ("running", None),
                ToolStatus::Completed => ("completed", None),
                ToolStatus::Canceled => ("canceled", None),
                ToolStatus::Failed(error) => ("failed", Some(error)),
            };
            let content = json!({
                "provider": call.provider, "callId": call.call_id, "name": call.name, "mcp": call.mcp,
                "status": status, "error": error, "detail": call.detail, "metadata": call.metadata,
                "agentMessage": call.agent_message,
            });
            ("tool_call", content)
        }
        Content::Tasks(list) => {
            let content =
                json!({ "provider": list.provider, "items": list.tasks, "activity": list.news });
            ("todo_list", content)
        }
        Content::Notice(notice) => {
            let level = match notice.level {
                Level::Info => "info",
                Level::Warning => "warning",
                Level::Error => "error",
            };
            let source = if notice.is_error {
                "error"
            } else {
                "notification"
            };
            let content =
                json!({ "sourceType": source, "level": level, "message": notice.message });
            ("notification", content)
        }
        Content::Compaction(own) => {
            let trigger = |is_automatic| if is_automatic { "auto" } else { "manual" };
            let content = json!({
                "status": if own.is_done { "completed" } else { "loading" },
                "trigger": own.is_automatic.map(trigger), "preTokens": own.tokens_before,
            });
            ("compaction", content)
        }
        Content::ProviderSwitch(switch) => {
            let mut content = match &switch.switched {
                Switched::Asked {
                    from_provider,
                    to_provider,
                    from_model,
                    to_model,
                } => json!({
                    "fromProvider": from_provider, "toProvider": to_provider, "fromModel": from_model,
                    "toModel": to_model,
                }),
                Switched::Done(done) => serde_json::to_value(done).unwrap(),
            };
            content["type"] = Value::Null;
            content["pendingClientMessageId"] = json!(switch.pending);
            ("provider_switch", content)
        }
        Content::Plugin(plugin) => {
            let content = json!({
                "pluginId": plugin.plugin_id, "pluginItemId": plugin.item_id, "itemKind": plugin.kind,
                "version": plugin.version, "data": plugin.data,
            });
            ("plugin", content)
        }
    };
    let mut plain = json!({
        "kind": kind, "id": row.id, "turn": row.turn, "time": row.time.0,
        "metrics": (!row.metrics.is_empty()).then_some(&row.metrics),
        "at": row.position.as_ref().map(|at| json!([&*at.epoch, at.start, at.seq])),
    });
    if let (Value::Object(plain), Value::Object(content)) = (&mut plain, content) {
        plain.extend(content);
    }
    without_nulls(plain)
}

/// JavaScript leaves out what is not there. Here, `null` and nothing are the same.
fn without_nulls(mut value: Value) -> Value {
    if let Value::Object(fields) = &mut value {
        fields.retain(|_, value| !value.is_null());
    }
    value
}

fn plain_coverage(own: &Coverage) -> Value {
    let islands = own
        .islands
        .iter()
        .map(|one| json!([one.start, one.end, one.has_older]));
    without_nulls(json!({
        "epoch": &*own.epoch, "start": own.start, "end": own.end, "segment": own.segment,
        "islands": islands.collect::<Vec<_>>(),
    }))
}

fn live_through(story: Story) {
    let mut chat = Chat::default();
    let mut settled = vec![];
    let mut live = vec![];
    for (number, step) in story.steps.into_iter().enumerate() {
        let came = act(&mut chat, step.act);
        step.settled.apply(&mut settled);
        step.live.apply(&mut live);
        let at = format!("story {}, step {number}", story.seed);
        same(&at, "came", &came, &step.came);
        same_rows(&at, "settled", &chat.rows.settled, &settled);
        same_rows(&at, "live", &chat.rows.live, &live);
        let coverage = chat.coverage.as_ref().map(plain_coverage);
        same(&at, "coverage", &coverage, &step.coverage);
    }
}

fn same<T: Debug + PartialEq>(at: &str, what: &str, own: &T, original: &T) {
    assert_eq!(own, original, "{at}: {what}, here on the left");
}

fn same_rows(at: &str, lane: &str, own: &[Arc<Row>], original: &[Value]) {
    for (index, (own, original)) in own.iter().zip(original).enumerate() {
        let original = without_nulls(original.clone());
        same(at, &format!("{lane} row {index}"), &plain(own), &original);
    }
    same(
        at,
        &format!("number of {lane} rows"),
        &own.len(),
        &original.len(),
    );
}

fn live_through_all(stories: &str) {
    let mut count = 0;
    for story in stories.lines() {
        live_through(serde_json::from_str(story).unwrap());
        count += 1;
    }
    assert!(count > 0);
}

#[test]
fn it_shows_what_the_original_showed() {
    live_through_all(include_str!("original-chat.jsonl"));
}

#[test]
#[ignore = "needs new stories in PASEO_STORIES"]
fn a_new_chat_looks_the_same() {
    let stories = std::env::var("PASEO_STORIES").unwrap();
    live_through_all(&std::fs::read_to_string(stories).unwrap());
}
