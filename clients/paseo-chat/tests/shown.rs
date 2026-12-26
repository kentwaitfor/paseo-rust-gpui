//! Looks at random chats that the original app looked at, and has to see the same.
//!
//! `clients/compare/record-shown.mjs` made them.

use std::collections::HashSet;
use std::sync::Arc;

use paseo_chat::{Around, Display, Footer, Indent, Item, Placed, Shown, show};
use paseo_client::chat::{
    Compaction, Content, Level, Notice, Plugin, Position, Prompt, ProviderSwitch, Reply, Row, Rows,
    Switched, TaskList, TaskNews, Thought, Time, ToolCall, ToolStatus,
};
use paseo_client::creation::Boundary;
use paseo_client::directory::OpenTurn;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Chat {
    seed: u64,
    rows: Vec<Value>,
    looks: Vec<Look>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Look {
    /// How many of the rows are live.
    live: usize,
    display: String,
    auto_expand_reasoning: bool,
    has_pending_permission: bool,
    turn: Option<Turn>,
    opened: HashSet<String>,
    kept: HashSet<String>,
    shown: Value,
}

#[derive(Deserialize)]
struct Turn {
    id: Option<String>,
    started: Option<i64>,
}

fn read<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn row(own: &Value) -> Arc<Row> {
    let text = |key: &str| read::<Option<String>>(&own[key]).unwrap_or_default();
    let content = match &*text("kind") {
        "user_message" => Content::Prompt(Prompt {
            text: text("text"),
            message_id: read(&own["messageId"]),
            ..Prompt::default()
        }),
        "assistant_message" => Content::Reply(Reply {
            text: text("text"),
            message_id: read(&own["messageId"]),
        }),
        "thought" => Content::Thought(Thought {
            text: text("text"),
            is_streaming: read(&own["isStreaming"]),
        }),
        "tool_call" => Content::ToolCall(Box::new(ToolCall {
            provider: text("provider"),
            call_id: text("callId"),
            name: text("name"),
            mcp: read(&own["mcp"]),
            status: match &*text("status") {
                "running" => ToolStatus::Running,
                "completed" => ToolStatus::Completed,
                "canceled" => ToolStatus::Canceled,
                _ => ToolStatus::Failed(read(&own["error"])),
            },
            detail: read(&own["detail"]),
            metadata: None,
            agent_message: read(&own["agentMessage"]),
        })),
        "todo_list" => Content::Tasks(TaskList {
            provider: text("provider"),
            tasks: vec![],
            news: TaskNews::Created { count: 1 },
        }),
        "notification" => Content::Notice(Notice {
            level: Level::Info,
            is_error: false,
            message: text("message"),
        }),
        "compaction" => Content::Compaction(Compaction {
            is_done: true,
            is_automatic: None,
            tokens_before: None,
        }),
        "provider_switch" => Content::ProviderSwitch(Box::new(ProviderSwitch {
            pending: None,
            switched: Switched::Asked {
                from_provider: text("fromProvider"),
                to_provider: text("toProvider"),
                from_model: None,
                to_model: None,
            },
        })),
        "plugin" => Content::Plugin(Box::new(Plugin {
            plugin_id: text("pluginId"),
            item_id: text("pluginItemId"),
            kind: text("itemKind"),
            version: read(&own["version"]),
            data: own["data"].clone(),
        })),
        other => panic!("{other} is not a kind of row"),
    };
    let position = read::<Option<(String, i64, i64)>>(&own["at"]);
    Arc::new(Row {
        id: text("id"),
        position: position.map(|(epoch, start, seq)| Position {
            epoch: epoch.into(),
            start,
            seq,
        }),
        turn: read(&own["turn"]),
        time: Time(read(&own["time"])),
        metrics: read::<Option<_>>(&own["metrics"]).unwrap_or_default(),
        content,
    })
}

fn plain_footer(footer: &Footer) -> Value {
    let replies = footer.replies.iter().map(|row| match &row.content {
        Content::Reply(reply) => &*reply.text,
        other => panic!("{other:?} is not a reply"),
    });
    let replies: Vec<_> = replies.collect();
    let took = footer.timing.and_then(|timing| timing.took);
    let forks = [true, false].map(|takes_rows| match footer.boundary(takes_rows) {
        Some(Boundary::Row(at)) => json!([&*at.epoch, at.seq]),
        Some(Boundary::Message(id)) => json!(id),
        Some(Boundary::Now) | None => Value::Null,
    });
    json!({
        "forks": forks, "id": footer.id, "ended": footer.timing.map(|timing| timing.ended.0),
        "took": took.map(|took| took.as_millis() as i64),
        "metrics": (!footer.metrics.is_empty()).then_some(&footer.metrics),
        "copies": (!replies.is_empty()).then(|| replies.join("\n\n")),
    })
}

/// An item as the recording has it.
fn plain(placed: &Placed) -> Value {
    let item = &placed.item;
    let (kind, content) = match item {
        Item::Message(own) => (
            "user_message",
            json!({ "text": own.text, "sender": own.sender }),
        ),
        Item::Group(own) => {
            let calls: Vec<_> = own.calls.iter().map(|call| &call.id).collect();
            let content = json!({
                "calls": calls, "isRunning": own.is_running, "sentence": own.work.sentence(),
                "hasThoughts": own.work.thoughts,
            });
            ("group", content)
        }
        Item::Folded(own) => {
            let content = json!({
                "isOpen": own.is_open, "host": own.host, "sentence": own.work.sentence(),
                "hasThoughts": own.work.thoughts,
            });
            ("turn_summary", content)
        }
        Item::Row(row) => match &row.content {
            Content::Prompt(own) => ("user_message", json!({ "text": own.text })),
            Content::Reply(own) => ("assistant_message", json!({ "text": own.text })),
            Content::Thought(own) => (
                "thought",
                json!({ "text": own.text, "isStreaming": own.is_streaming }),
            ),
            Content::ToolCall(own) => (
                "tool_call",
                json!({ "name": own.name, "detail": own.detail }),
            ),
            Content::Tasks(_) => ("todo_list", json!({})),
            Content::Notice(_) => ("notification", json!({})),
            Content::Compaction(_) => ("compaction", json!({})),
            Content::ProviderSwitch(_) => ("provider_switch", json!({})),
            Content::Plugin(_) => ("plugin", json!({})),
        },
    };
    let mut plain = json!({
        "kind": kind, "id": item.id(), "turn": item.turn(), "time": item.time().0,
        "metrics": (!item.metrics().is_empty()).then(|| item.metrics()),
        "at": item.position().map(|at| json!([&*at.epoch, at.start, at.seq])),
        "gap": placed.gap_below, "footer": placed.footer.as_ref().map(plain_footer),
        "isClose": placed.is_close_to_footer, "isFirst": placed.is_first_prompt, "isLast": placed.is_last_prompt,
        "isLastStep": placed.is_last_step, "isLive": placed.is_streaming,
        "indent": match placed.indent {
            Indent::None => "none",
            Indent::Opened => "opened",
            Indent::Nested => "nested",
            Indent::LastNested => "lastNested",
        },
    });
    if let (Value::Object(plain), Value::Object(content)) = (&mut plain, content) {
        plain.extend(content);
    }
    plain
}

fn plain_shown(shown: &Shown, rows: &[Arc<Row>]) -> Value {
    let (settled, live) = shown.placed.split_at(shown.settled);
    let lane = |lane: &[Placed]| lane.iter().map(plain).collect::<Vec<_>>();
    let stand_ins = rows
        .iter()
        .filter_map(|row| Some([&*row.id, shown.stand_in(&row.id)?]));
    let live_turn = shown.live_turn.as_ref().map(|turn| {
        let calls: Vec<_> = turn.calls.iter().map(|call| &call.id).collect();
        json!({ "hostId": turn.host, "callIds": calls })
    });
    json!({
        "settled": lane(settled), "live": lane(live), "footer": shown.footer.as_ref().map(plain_footer),
        "runningSince": shown.running_since.map(|time| time.0), "liveTurn": live_turn,
        "standIns": stand_ins.collect::<Vec<_>>(),
    })
}

/// JavaScript leaves out what is not there, and has one kind of number.
fn alike(value: Value) -> Value {
    match value {
        Value::Object(fields) => {
            let fields = fields.into_iter().filter(|(_, value)| !value.is_null());
            fields.map(|(name, value)| (name, alike(value))).collect()
        }
        Value::Array(all) => all.into_iter().map(alike).collect(),
        Value::Number(number) => json!(number.as_f64()),
        other => other,
    }
}

fn look_at_all(chats: &str) {
    let mut count = 0;
    for chat in chats.lines() {
        let chat: Chat = serde_json::from_str(chat).unwrap();
        let all: Vec<_> = chat.rows.iter().map(row).collect();
        for (number, look) in chat.looks.into_iter().enumerate() {
            let (settled, live) = all.split_at(all.len() - look.live);
            let rows = Rows {
                settled: settled.to_vec(),
                live: live.to_vec(),
            };
            let turn = look.turn.map(|turn| OpenTurn {
                id: turn.id,
                started: turn.started.map(Time),
            });
            let around = Around {
                display: match &*look.display {
                    "full" => Display::Full,
                    "collapseToolCalls" => Display::Grouped,
                    _ => Display::Folded,
                },
                shows_thoughts: look.auto_expand_reasoning,
                turn: turn.as_ref(),
                waits_for_permission: look.has_pending_permission,
                opened: &look.opened,
                kept: &look.kept,
            };
            let own = alike(plain_shown(&show(&rows, &around), &all));
            let original = alike(look.shown);
            let at = format!("chat {}, look {number}", chat.seed);
            for lane in ["settled", "live"] {
                let lanes = (own[lane].as_array(), original[lane].as_array());
                let (Some(own), Some(original)) = lanes else {
                    panic!("{at}: no {lane} rows");
                };
                for (index, (own, original)) in own.iter().zip(original).enumerate() {
                    assert_eq!(own, original, "{at}, {lane} {index}: here on the left");
                }
            }
            assert_eq!(own, original, "{at}: here on the left");
        }
        count += 1;
    }
    assert!(count > 0);
}

#[test]
fn it_shows_what_the_original_showed() {
    look_at_all(include_str!("original-shown.jsonl"));
}

#[test]
#[ignore = "needs new chats in PASEO_SHOWN"]
fn a_new_chat_looks_the_same() {
    let file = std::env::var("PASEO_SHOWN").expect("PASEO_SHOWN names a file");
    look_at_all(&std::fs::read_to_string(file).unwrap());
}
