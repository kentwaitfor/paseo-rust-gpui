//! Does in a turn what the script says.

use std::collections::VecDeque;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use paseo_core::agents::{Outcome, Usage, Work};
use paseo_core::timeline::{Item, Task, ToolCall, ToolStatus};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep};
use uuid::Uuid;

use super::catalog::Pace;
use super::script::{Large, Script, Update};
use super::texts::{Piece, round, tokens, written_round};
use super::{FOLDER, Said, lock};
use crate::providers::{Event, What};

const CONTEXT_WINDOW: u64 = 128_000;
/// A picture of one pixel.
const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Wl4Kj8AAAAASUVORK5CYII=";

/// Where a turn's events go. A closed channel means that nobody listens, so errors do not matter.
#[derive(Clone)]
pub struct Out {
    events: mpsc::Sender<Event>,
    pub turn: String,
    message: String,
    /// What the conversation holds.
    said: Said,
}

impl Out {
    pub fn new(events: mpsc::Sender<Event>, turn: &str, said: Said) -> Self {
        Self {
            events,
            turn: turn.into(),
            message: Uuid::new_v4().to_string(),
            said,
        }
    }

    pub async fn send(&self, what: What) {
        let said = match &what {
            What::Item(item) => Some(item.clone()),
            What::Named { name, text, .. } => Some(Item::UserMessage {
                text: text.clone(),
                message_id: Some(name.clone()),
                client_message_id: None,
                images: vec![],
            }),
            _ => None,
        };
        lock(&self.said).extend(said);
        let turn = self.turn.clone();
        let _ = self.events.send(Event { turn, what }).await;
    }

    async fn say(&self, text: impl Into<String>) {
        self.say_as(self.message.clone(), text.into()).await;
    }

    async fn say_as(&self, message: String, text: String) {
        let message_id = Some(message);
        self.send(What::Item(Item::AssistantMessage { text, message_id }))
            .await;
    }

    async fn think(&self, text: impl Into<String>) {
        let text = text.into();
        self.send(What::Item(Item::Reasoning { text })).await;
    }

    async fn tool(&self, id: &str, name: &str, status: ToolStatus, detail: Value) {
        let call = ToolCall {
            mcp: None,
            call_id: format!("{}:{id}", self.turn),
            agent_message: None,
            name: name.into(),
            status,
            error: None,
            detail,
            metadata: None,
        };
        self.send(What::Item(call.into())).await;
    }

    pub async fn complete(&self, input: u64, output: u64, used: u64) {
        self.end(Some(usage(input, output, used))).await;
    }

    async fn end(&self, usage: Option<Usage>) {
        let metrics = vec![];
        self.send(What::Ended(Outcome::Completed { usage, metrics }))
            .await;
    }
}

fn usage(input: u64, output: u64, used: u64) -> Usage {
    Usage {
        input_tokens: Some(input),
        output_tokens: Some(output),
        context_window_max_tokens: Some(CONTEXT_WINDOW),
        context_window_used_tokens: Some(used),
        ..Usage::default()
    }
}

/// `pause` is the time between two pieces of a reply that the agent's options give.
pub async fn play(out: Out, script: Script, pace: Pace, pause: Duration) {
    match script {
        Script::Fail => {
            let error = "Requested mock provider failure".into();
            out.send(What::Ended(Outcome::Failed {
                error,
                code: None,
                details: None,
            }))
            .await;
        }
        Script::Think => {
            out.think("Diagnostic first paragraph.").await;
            sleep(Duration::from_secs(1)).await;
            out.think("\n\n").await;
            sleep(Duration::from_secs(1)).await;
            out.think("Diagnostic second paragraph.").await;
            sleep(Duration::from_millis(1_500)).await;
            out.say("Done.").await;
            out.end(None).await;
        }
        Script::Hold(time) => {
            command(&out, "held-shell", time).await;
            out.say("Held command completed.").await;
            out.complete(0, 0, 0).await;
        }
        Script::Background(time) => {
            let command = sleep_command(time);
            out.send(What::Background(Some(vec![Work {
                id: format!("{}:background-shell", out.turn),
                kind: "shell".into(),
                description: Some(command.clone()),
                command: Some(command),
                can_stop: false,
            }])))
            .await;
            out.say("Started a background shell command.").await;
            out.end(None).await;
            sleep(time).await;
            out.send(What::Background(Some(vec![]))).await;
        }
        Script::Replay { speaks_first } => {
            if speaks_first {
                out.say("Running the foreground command.").await;
            }
            command(&out, "steering-replay-shell", Duration::from_secs(5)).await;
            out.say("Foreground command completed after steering.")
                .await;
            out.complete(0, 0, 0).await;
        }
        Script::Stream(text) => {
            let pieces = tokens(&text).into_iter().map(|token| (token, pause));
            stream(&out, pieces.collect()).await;
        }
        Script::Say(text) => {
            out.say(text).await;
            out.end(None).await;
        }
        Script::Ask(request) => out.send(What::Asked(request)).await,
        Script::Large { bytes, kind } => large(&out, bytes, kind).await,
        Script::Updates { count, kind } => updates(&out, count, kind).await,
        Script::SplitFences => {
            let long = Duration::from_millis(800);
            let pieces = [
                (
                    "Here is the first snippet:\n\n```ts\nconst answer = 42;\nconsole.log(answer);\n",
                    pause,
                ),
                ("`", long),
                ("``\n\nAnd a second one:\n\n```sh\necho done\n", pause),
                ("`", long),
                ("``\n\nBoth blocks are closed.", pause),
            ];
            stream(
                &out,
                pieces.map(|(text, pause)| (text.into(), pause)).into(),
            )
            .await;
        }
        Script::Work => work(&out, pace).await,
        Script::Silence => std::future::pending().await,
        Script::Messages(count) => {
            for number in 1..=count {
                let text = format!("Synthetic pre-echo message {number}");
                out.say_as(format!("{}-{number}", out.message), text).await;
            }
            out.complete(0, 0, 0).await;
        }
    }
}

fn sleep_command(time: Duration) -> String {
    format!("sleep {}", time.as_millis().div_ceil(1_000))
}

async fn command(out: &Out, id: &str, time: Duration) {
    let mut detail = json!({
        "type": "shell",
        "command": sleep_command(time),
        "cwd": FOLDER,
    });
    out.tool(id, "bash", ToolStatus::Running, detail.clone())
        .await;
    sleep(time).await;
    detail["output"] = "".into();
    detail["exitCode"] = 0.into();
    out.tool(id, "bash", ToolStatus::Completed, detail).await;
}

/// Says each piece and waits for its time.
async fn stream(out: &Out, pieces: Vec<(String, Duration)>) {
    let count = pieces.len() as u64;
    for (text, pause) in pieces {
        out.say(text).await;
        sleep(pause).await;
    }
    out.complete(0, count, count * 2).await;
}

/// Works round after round until the model's time is over.
async fn work(out: &Out, pace: Pace) {
    let end = Instant::now() + pace.length;
    let (mut rounds, mut bursts, mut said) = (0, 0, 0);
    let mut pieces = VecDeque::new();
    while Instant::now() < end {
        for _ in 0..pace.burst.map_or(1, |burst| burst.size(bursts)) {
            if pieces.is_empty() {
                rounds += 1;
                pieces = match pace.burst {
                    Some(_) => written_round(rounds),
                    None => round(rounds),
                }
                .into();
            }
            let Some(piece) = pieces.pop_front() else {
                break;
            };
            match piece {
                Piece::Said(text) => {
                    said += 1;
                    out.say(text).await;
                }
                Piece::Thought(text) => {
                    said += 1;
                    out.think(text).await;
                }
                Piece::Tool {
                    name,
                    detail,
                    ended,
                } => {
                    let status = match ended {
                        true => ToolStatus::Completed,
                        false => ToolStatus::Running,
                    };
                    out.tool(&format!("{name}:{rounds}"), name, status, detail)
                        .await;
                }
                Piece::Used => {
                    let used = usage(u64::from(rounds) * 32, said, said * 2);
                    out.send(What::Used(used)).await;
                }
            }
        }
        bursts += 1;
        sleep(pace.pause).await;
    }
    out.say("\n\n_(end of synthetic stream)_\n").await;
    out.complete(u64::from(rounds) * 32, said, said * 2).await;
}

async fn updates(out: &Out, count: u64, kind: Update) {
    for index in 0..count {
        let text = format!("stress-update-{index}");
        match kind {
            Update::Text => out.say(text).await,
            Update::Todo => {
                let items = vec![Task {
                    id: None,
                    status: None,
                    text,
                    completed: index % 2 == 0,
                    active_form: None,
                }];
                out.send(What::Item(Item::Todo { items })).await;
            }
            Update::Tool => {
                let detail = json!({
                    "type": "shell",
                    "command": format!("echo stress-{index}"),
                    "output": format!("stress-{index}"),
                });
                let id = format!("stress:{index}");
                out.tool(&id, "Bash", ToolStatus::Completed, detail).await;
            }
        }
    }
    if kind == Update::Tool {
        out.say(format!("Completed {count} commands")).await;
    }
    out.complete(1, count, count).await;
}

async fn large(out: &Out, bytes: usize, kind: Large) {
    let fill = |word: &str| -> String {
        let line = format!("{word} {}\n", "x".repeat(96));
        line.chars().cycle().take(bytes).collect()
    };
    match kind {
        Large::Diff => {
            let file = "src/large-diff.ts";
            let diff = format!("diff --git a/{file} b/{file}\n{}", fill("diff"));
            let detail = json!({ "type": "edit", "filePath": file, "unifiedDiff": diff });
            out.tool("edit:large", "edit", ToolStatus::Completed, detail)
                .await;
        }
        Large::File => {
            let file = "src/large-file.txt";
            let detail = json!({ "type": "read", "filePath": file, "content": fill("file") });
            out.tool("read:large", "read", ToolStatus::Completed, detail)
                .await;
        }
        Large::Image => {
            let mut image = BASE64_STANDARD.decode(PIXEL).unwrap_or_default();
            image.resize(bytes.max(image.len()), 0);
            let data = BASE64_STANDARD.encode(image);
            let image = format!("![Synthetic image](data:image/png;base64,{data})");
            out.say(image).await;
        }
    }
    let bytes = bytes as u64;
    out.complete(1, bytes, bytes).await;
}
