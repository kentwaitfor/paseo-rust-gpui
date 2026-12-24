//! Paseo's own test provider. It answers without an AI service, so tests cost nothing and give
//! the same result every time. It is only there when `PASEO_NODE_ENV` is `development`.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use paseo_core::agents::{
    About, Action, Answer, Capabilities, Catalog, Change, Mode, Model, Outcome, Request,
    RequestKind, Session, Thinking, Usage,
};
use paseo_core::timeline::{Item, Task, ToolCall, ToolStatus};
use serde_json::{Map, Value, json};
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::providers::{
    Changed, Event, Handle, Opened, Opening, Provider, ProviderError, What, refuse_fixed_options,
};

pub const ID: &str = "mock";
const DEFAULT_MODEL: &str = "five-minute-stream";
const DEFAULT_MODE: &str = "load-test";
const DEFAULT_PACE: Duration = Duration::from_millis(40);
const CONTEXT_WINDOW: u64 = 128_000;

pub struct Mock;

impl Provider for Mock {
    fn about(&self) -> About {
        About {
            label: "Mock Load Test".into(),
            description: "Development-only provider that emits synthetic agent traffic for \
                          performance tests"
                .into(),
            docs: None,
            default_mode: Some(DEFAULT_MODE.into()),
            ..About::default()
        }
    }

    fn catalog<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        Box::pin(async {
            Ok(Some(Catalog {
                models: models(),
                modes: modes(),
            }))
        })
    }

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        Box::pin(async move {
            let Opening {
                cwd,
                config,
                resume,
                ..
            } = opening;
            let model = config.model.unwrap_or_else(|| DEFAULT_MODEL.into());
            let options = config.provider_options.unwrap_or_default();
            let text = |name: &str| options.get(name).and_then(Value::as_str).map(str::to_owned);
            let pace = options
                .get("mockStreamingAssistantIntervalMs")
                .and_then(Value::as_u64)
                .filter(|pace| *pace >= 1)
                .map_or(DEFAULT_PACE, |pace| Duration::from_millis(pace.min(1_000)));
            let mode = config.mode.unwrap_or_else(|| DEFAULT_MODE.into());
            let metadata = json!({ "model": model, "modeId": mode, "cwd": cwd });
            let id = resume.map(|session| session.id);
            let (sender, events) = mpsc::channel(256);
            Ok(Opened {
                session: Session {
                    id: id.unwrap_or_else(|| Uuid::new_v4().to_string()),
                    mode: Some(mode),
                    modes: modes(),
                    capabilities: CAPABILITIES,
                    usage_scope: Some(format!("{}:{model}", Uuid::new_v4())),
                    model: Some(model),
                    native_handle: None,
                    metadata: metadata.as_object().cloned().unwrap_or_default(),
                    ..Session::default()
                },
                events,
                handle: Arc::new(Conversation {
                    reply: text("mockStreamingAssistantResponse"),
                    pace,
                    events: sender,
                    turn: Mutex::new(None),
                }),
            })
        })
    }
}

const CAPABILITIES: Capabilities = Capabilities {
    streaming: true,
    saved_sessions: true,
    session_list: true,
    changing_modes: false,
    mcp_servers: false,
    reasoning: true,
    tools: true,
    rewind_conversation: true,
    rewind_files: true,
    rewind_both: true,
    added_instructions: None,
};

fn modes() -> Vec<Mode> {
    let mode = |id: &str, label: &str, description: &str, icon: &str, tier: &str| Mode {
        id: id.into(),
        label: label.into(),
        description: Some(description.into()),
        icon: Some(icon.into()),
        color_tier: Some(tier.into()),
        permission_tier: Some(tier.into()),
        unattended: false,
    };
    vec![
        mode(
            DEFAULT_MODE,
            "Load Test",
            "Streams repeated markdown, reasoning, and tool calls for app stress testing",
            "ShieldOff",
            "dangerous",
        ),
        mode(
            "approval-test",
            "Approval Test",
            "Alternate development-only permission mode for preference tests",
            "ShieldCheck",
            "safe",
        ),
    ]
}

/// Paseo's list, with the paces that its texts promise.
fn models() -> Vec<Model> {
    let model =
        |id: &str, label: &str, description: Option<&str>, length: u64, interval: u64| Model {
            id: id.into(),
            label: label.into(),
            description: description.map(str::to_owned),
            metadata: Map::from_iter([
                ("durationMs".into(), length.into()),
                ("intervalMs".into(), interval.into()),
            ]),
            ..Model::default()
        };
    let thinks = |model: Model, levels: &[(&str, &str)]| Model {
        thinking: levels
            .iter()
            .map(|(id, label)| Thinking {
                id: (*id).into(),
                label: (*label).into(),
                description: None,
                metadata: Map::new(),
            })
            .collect(),
        default_thinking: levels.first().map(|(id, _)| (*id).into()),
        ..model
    };
    let levels = [("low", "Low"), ("medium", "Medium"), ("high", "High")];
    let mut bursty = model(
        "bursty-stream",
        "Bursty stream",
        Some(
            "Emits tokens in uneven bursts separated by idle gaps, reproducing the lumpy arrival \
             pattern real models produce. Use this to measure streaming smoothness.",
        ),
        60_000,
        0,
    );
    for (name, value) in [
        ("burstMinTokens", 1),
        ("burstMaxTokens", 40),
        ("burstGapMs", 90),
    ] {
        bursty.metadata.insert(name.into(), value.into());
    }
    vec![
        Model {
            aliases: vec!["legacy-five-minute-stream".into()],
            default: true,
            ..thinks(
                model(
                    DEFAULT_MODEL,
                    "Five minute stream",
                    Some(
                        "Realistic agent flow streamed as sub-word tokens for five minutes (good \
                         for scroll/coalesce debugging).",
                    ),
                    300_000,
                    40,
                ),
                &levels,
            )
        },
        model(
            "thirty-minute-stream",
            "Thirty minute stream",
            Some("Long-running realistic stream for extended scroll-anchor debugging."),
            1_800_000,
            50,
        ),
        Model {
            retired: true,
            ..thinks(
                model(
                    "legacy-five-minute-stream",
                    "Legacy five minute stream",
                    None,
                    300_000,
                    40,
                ),
                &levels,
            )
        },
        model(
            "one-minute-stream",
            "One minute stream",
            Some("Shorter realistic stream for quick manual checks."),
            60_000,
            40,
        ),
        bursty,
        thinks(
            model(
                "ten-second-stream",
                "Ten second stream",
                Some("Fast realistic stream for tests and smoke checks."),
                10_000,
                5,
            ),
            &levels,
        ),
        thinks(
            model(
                "max-only-thinking-stream",
                "Max-only thinking stream",
                Some("Fast realistic stream with one supported thinking level."),
                10_000,
                5,
            ),
            &[("max", "Max")],
        ),
        Model {
            retired: true,
            ..model(
                "e2e-fast-stream",
                "E2E fast stream",
                Some("Short deterministic stream for browser tests."),
                2_000,
                20,
            )
        },
    ]
}

struct Conversation {
    /// A fixed reply to every message that asks for nothing special.
    reply: Option<String>,
    pace: Duration,
    events: mpsc::Sender<Event>,
    turn: Mutex<Option<Running>>,
}

/// A turn, which may already be over.
struct Running {
    out: Out,
    task: JoinHandle<()>,
    /// What the turn waits for.
    request: Option<String>,
}

impl Drop for Conversation {
    fn drop(&mut self) {
        if let Some(turn) = self.turn.get_mut().take() {
            turn.task.abort();
        }
    }
}

impl Handle for Conversation {
    fn prompt<'a>(
        &'a self,
        turn: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let out = Out {
                events: self.events.clone(),
                turn: turn.to_owned(),
                message: Uuid::new_v4().to_string(),
            };
            let mut request = None;
            let copy = out.clone();
            let task = if asks_for(text, &["turn", "failure"]) {
                tokio::spawn(fail(copy))
            } else if let Some(time) = held(text) {
                tokio::spawn(hold(copy, time))
            } else if let Some(reply) = &self.reply {
                tokio::spawn(stream(copy, reply.clone(), self.pace))
            } else if let Some(asked) = request_for(text, turn) {
                request = Some(asked.id.clone());
                tokio::spawn(async move { copy.send(What::Asked(Box::new(asked))).await })
            } else if let Some(updates) = Updates::asked(text) {
                tokio::spawn(emit(copy, updates))
            } else {
                return Err(ProviderError(
                    "The test provider cannot do this in the Rust daemon yet".into(),
                ));
            };
            *self.turn.lock().await = Some(Running { out, task, request });
            Ok(())
        })
    }

    fn can_steer(&self) -> bool {
        true
    }

    fn steer<'a>(
        &'a self,
        turn: &'a str,
        _text: &'a str,
    ) -> BoxFuture<'a, Result<bool, ProviderError>> {
        Box::pin(async move {
            let current = self.turn.lock().await;
            Ok(current.as_ref().is_some_and(|current| {
                current.out.turn == turn
                    && (current.request.is_some() || !current.task.is_finished())
            }))
        })
    }

    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let mut current = self.turn.lock().await;
            if let Some(Running { out, task, .. }) = current.take_if(|now| now.out.turn == turn) {
                task.abort();
                // Nothing may come after the end of the turn.
                let _ = task.await;
                let reason = "Interrupted".into();
                out.send(What::Ended(Outcome::Canceled { reason })).await;
            }
            Ok(())
        })
    }

    fn answer<'a>(
        &'a self,
        request: &'a str,
        answer: &'a Answer,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let mut current = self.turn.lock().await;
            let asked = current.take_if(|now| now.request.as_deref() == Some(request));
            let Some(Running { out, .. }) = asked else {
                return Err(ProviderError(format!("Nothing waits for {request}")));
            };
            out.complete(0, 0, 0).await;
            // Paseo tells clients about the answer only after the turn that it ends.
            let (request, answer) = (request.to_owned(), answer.clone());
            out.send(What::Answered { request, answer }).await;
            Ok(())
        })
    }

    /// Takes any mode, model and thinking level, as Paseo's does.
    fn change<'a>(&'a self, change: &'a Change) -> BoxFuture<'a, Result<Changed, ProviderError>> {
        Box::pin(async move {
            if let Change::Options(options) = change {
                refuse_fixed_options(ID, options.keys())?;
            }
            Ok(Changed::default())
        })
    }
}

/// Where a turn's events go. A closed channel means that nobody listens, so errors do not matter.
#[derive(Clone)]
struct Out {
    events: mpsc::Sender<Event>,
    turn: String,
    message: String,
}

impl Out {
    async fn send(&self, what: What) {
        let turn = self.turn.clone();
        let _ = self.events.send(Event { turn, what }).await;
    }

    async fn say(&self, text: String) {
        let message_id = Some(self.message.clone());
        self.send(What::Item(Item::AssistantMessage { text, message_id }))
            .await;
    }

    async fn complete(&self, input: u64, output: u64, used: u64) {
        let usage = Some(Usage {
            input_tokens: Some(input),
            output_tokens: Some(output),
            context_window_max_tokens: Some(CONTEXT_WINDOW),
            context_window_used_tokens: Some(used),
            ..Usage::default()
        });
        self.send(What::Ended(Outcome::Completed {
            usage,
            metrics: vec![],
        }))
        .await;
    }
}

async fn stream(out: Out, reply: String, pace: Duration) {
    let tokens = tokens(&reply);
    let count = tokens.len() as u64;
    for token in tokens {
        out.say(token).await;
        tokio::time::sleep(pace).await;
    }
    out.complete(0, count, count * 2).await;
}

async fn fail(out: Out) {
    let error = "Requested mock provider failure".into();
    out.send(What::Ended(Outcome::Failed { error, code: None }))
        .await;
}

async fn hold(out: Out, time: Duration) {
    let mut detail = json!({
        "type": "shell",
        "command": format!("sleep {}", time.as_millis().div_ceil(1_000)),
        "cwd": "/tmp/paseo-mock-load",
    });
    let call = |status, detail| {
        What::Item(Item::from(ToolCall {
            mcp: None,
            call_id: format!("{}:held-shell", out.turn),
            name: "bash".into(),
            status,
            error: None,
            detail,
            metadata: None,
        }))
    };
    out.send(call(ToolStatus::Running, detail.clone())).await;
    tokio::time::sleep(time).await;
    detail["output"] = "".into();
    detail["exitCode"] = 0.into();
    out.send(call(ToolStatus::Completed, detail)).await;
    out.say("Held command completed.".into()).await;
    out.complete(0, 0, 0).await;
}

/// "Hold a running shell tool call for 1500ms".
fn held(prompt: &str) -> Option<Duration> {
    const LONGEST: u64 = 30 * 60 * 1_000;
    let prompt = prompt.to_lowercase();
    let (_, rest) = prompt.split_once("hold a running shell tool call for ")?;
    let time: u64 = rest.split_once("ms")?.0.parse().ok()?;
    Some(Duration::from_millis(time.min(LONGEST)))
}

/// Whether the prompt has "emit a synthetic", or the same without "a", and then `what`.
fn asks_for(prompt: &str, what: &[&str]) -> bool {
    let words: Vec<String> = prompt.split_whitespace().map(str::to_lowercase).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    (0..words.len()).any(|start| {
        let rest = match &words[start..] {
            ["emit", "a", "synthetic", rest @ ..] | ["emit", "synthetic", rest @ ..] => rest,
            _ => return false,
        };
        let Some((last, first)) = what.split_last() else {
            return true;
        };
        rest.starts_with(first)
            && rest
                .get(first.len())
                .is_some_and(|word| word.starts_with(last))
    })
}

fn request_for(prompt: &str, turn: &str) -> Option<Request> {
    let request = |kind, id: &str, name: &str, title: &str, input: Value, source: &str| Request {
        mcp: None,
        id: format!("mock-{id}-{turn}"),
        provider: ID.into(),
        name: name.into(),
        kind,
        title: Some(title.into()),
        description: None,
        input: input.as_object().cloned(),
        detail: None,
        suggestions: None,
        actions: None,
        metadata: json!({ "source": source }).as_object().cloned(),
    };
    if asks_for(prompt, &["plan", "approval"]) {
        let plan = "1. Add the (c) README note.\n2. Run --name=\"my repo\".\n3. Verify ---buzz in the diff.";
        let action = |id: &str, label: &str, behavior: &str, variant: &str| Action {
            id: id.into(),
            label: label.into(),
            behavior: behavior.into(),
            variant: Some(variant.into()),
            intent: Some(id.into()),
        };
        let input = json!({ "plan": plan });
        let kind = RequestKind::Plan;
        return Some(Request {
            description: Some("Review the proposed plan before implementation starts.".into()),
            actions: Some(vec![
                action("implement", "Implement", "allow", "primary"),
                action("dismiss", "Dismiss", "deny", "secondary"),
            ]),
            ..request(
                kind,
                "plan",
                "MockPlanApproval",
                "Plan",
                input,
                "mock_plan_approval",
            )
        });
    }
    // The original has more sets of questions. They are left to its own tests of the app.
    let special = [
        "long previews",
        "with links",
        "free",
        "text-only",
        "text only",
    ];
    let lower = prompt.to_lowercase();
    if !asks_for(prompt, &["question"]) || special.iter().any(|words| lower.contains(words)) {
        return None;
    }
    let mut preview = String::from(ROLLOUT_PREVIEW);
    for step in 1..=40 {
        preview.push_str(&format!("// rollout step {step}\n"));
    }
    preview.push_str("// LAST PREVIEW LINE");
    let input = json!({ "questions": [
        {
            "question": "Which surface should this apply to?",
            "header": "surface",
            "options": [{ "label": "App" }, { "label": "Desktop" }],
            "multiSelect": false,
        },
        {
            "question": "Which rollout should we use?",
            "header": "rollout",
            "options": [
                { "label": "Immediately" },
                { "label": "Behind feature flag", "preview": preview },
            ],
            "multiSelect": false,
        },
        {
            "question": "What success criteria should we use?",
            "header": "success",
            "options": [],
            "multiSelect": false,
            "placeholder": "Describe success...",
        },
    ] });
    let kind = RequestKind::Question;
    Some(request(
        kind,
        "questions",
        "MockQuestions",
        "Questions",
        input,
        "mock_questions",
    ))
}

const ROLLOUT_PREVIEW: &str = r#"Ship it dark behind the new-surface flag, then turn it on for internal users before everyone else.

if (flags.enabled("new-surface")) {
  render(<NewSurface />);
}
"#;

/// "Emit 3 tool agent stream updates": a number of small updates at once.
#[derive(Debug, PartialEq, Eq)]
struct Updates {
    count: u64,
    kind: UpdateKind,
}

#[derive(Debug, PartialEq, Eq)]
enum UpdateKind {
    Todo,
    Text,
    Tool,
}

impl Updates {
    fn asked(prompt: &str) -> Option<Self> {
        let words: Vec<String> = prompt.split_whitespace().map(str::to_lowercase).collect();
        (0..words.len()).find_map(|start| {
            let ["emit", count, rest @ ..] = &*words[start..]
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
            else {
                return None;
            };
            let (kind, rest) = match rest {
                ["tool", rest @ ..] => (UpdateKind::Tool, rest),
                ["coalesced", rest @ ..] => (UpdateKind::Text, rest),
                rest => (UpdateKind::Todo, rest),
            };
            let ["agent", "stream", last, ..] = rest else {
                return None;
            };
            let count = count.parse().ok().filter(|count| *count > 0)?;
            last.starts_with("updates").then_some(Self {
                count: std::cmp::min(count, 5_000),
                kind,
            })
        })
    }
}

async fn emit(out: Out, Updates { count, kind }: Updates) {
    for index in 0..count {
        match kind {
            UpdateKind::Text => out.say(format!("stress-update-{index}")).await,
            UpdateKind::Todo => {
                let text = format!("stress-update-{index}");
                let items = vec![Task {
                    id: None,
                    status: None,
                    text,
                    completed: index % 2 == 0,
                    active_form: None,
                }];
                out.send(What::Item(Item::Todo { items })).await;
            }
            UpdateKind::Tool => {
                let call = ToolCall {
                    mcp: None,
                    call_id: format!("{}:stress:{index}", out.turn),
                    name: "Bash".into(),
                    status: ToolStatus::Completed,
                    error: None,
                    detail: json!({
                        "type": "shell",
                        "command": format!("echo stress-{index}"),
                        "output": format!("stress-{index}"),
                    }),
                    metadata: None,
                };
                out.send(What::Item(call.into())).await;
            }
        }
    }
    if kind == UpdateKind::Tool {
        out.say(format!("Completed {count} commands")).await;
    }
    out.complete(1, count, count).await;
}

/// Splits text the way a model streams it: short words whole, longer ones in pieces of four
/// characters. Spaces stay in front of the word after them.
fn tokens(text: &str) -> Vec<String> {
    let mut tokens = vec![];
    let mut rest = text;
    while !rest.is_empty() {
        let word_start = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        let (space, after) = rest.split_at(word_start);
        let word_end = after.find(char::is_whitespace).unwrap_or(after.len());
        let (word, after) = after.split_at(word_end);
        rest = after;
        // The original counts UTF-16 units.
        if word.encode_utf16().count() <= 5 {
            tokens.push(format!("{space}{word}"));
            continue;
        }
        let chars: Vec<char> = word.chars().collect();
        for (index, piece) in chars.chunks(4).enumerate() {
            let piece: String = piece.iter().collect();
            tokens.push(if index == 0 {
                format!("{space}{piece}")
            } else {
                piece
            });
        }
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_splits_into_pieces_that_make_the_same_text() {
        assert_eq!(
            tokens("## Reply\n\nstreaming it"),
            ["##", " Reply", "\n\nstre", "amin", "g", " it"]
        );
        let odd = " leading, caf\u{e9}s and \u{1f642}\u{1f642}\u{1f642} end \n";
        assert_eq!(tokens(odd).concat(), odd);
    }

    #[test]
    fn the_number_and_kind_of_updates_come_from_the_message() {
        let asked = |text| Updates::asked(text).map(|updates| (updates.count, updates.kind));
        assert_eq!(
            asked("Emit 3 tool agent stream updates"),
            Some((3, UpdateKind::Tool))
        );
        assert_eq!(
            asked("Please emit 9000 agent stream updates."),
            Some((5_000, UpdateKind::Todo))
        );
        assert_eq!(asked("emit 0 agent stream updates"), None);
        assert_eq!(asked("Say hello"), None);
    }

    #[test]
    fn the_message_chooses_what_happens() {
        let time = held("Hold a running shell tool call for 1500ms");
        assert_eq!(time, Some(Duration::from_millis(1_500)));
        assert_eq!(held("Hold a running shell tool call for a while"), None);
        assert!(asks_for(
            "Please emit a synthetic turn failure.",
            &["turn", "failure"]
        ));
        assert!(!asks_for("Emit synthetic", &["turn", "failure"]));
        let kind = |prompt| request_for(prompt, "t").map(|request| request.kind);
        assert_eq!(
            kind("emit synthetic plan approval"),
            Some(RequestKind::Plan)
        );
        assert_eq!(
            kind("Emit synthetic questions"),
            Some(RequestKind::Question)
        );
        assert_eq!(kind("Say hello"), None);
    }
}
