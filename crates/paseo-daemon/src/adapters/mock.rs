//! Paseo's own test provider. It answers without an AI service, so tests cost nothing and give
//! the same result every time. It is only there when `PASEO_NODE_ENV` is `development`.

mod catalog;
mod play;
mod requests;
mod script;
mod texts;

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use paseo_core::agents::{
    About, Answer, Capabilities, Catalog, Change, Command, CommandKind, Earlier, Outcome, Prompt,
    Session,
};
use paseo_core::timeline::{Cut, Item};
use serde_json::{Map, Value, json};
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;
use uuid::Uuid;

use self::catalog::{DEFAULT_MODE, DEFAULT_MODEL, models, modes, pace};
use self::play::{Out, play};
use self::script::{Replies, Script, delay};
use crate::providers::{
    Changed, Event, Extent, Handle, Opened, Opening, Past, Provider, ProviderError, Rewound, Row,
    Search, What, refuse_fixed_options,
};

pub const ID: &str = "mock";
const DEFAULT_PAUSE: Duration = Duration::from_millis(40);
/// Where its commands say that they run.
const FOLDER: &str = "/tmp/paseo-mock-load";

#[derive(Default)]
pub struct Mock {
    /// What was said in each conversation, as long as the daemon runs.
    said: StdMutex<HashMap<String, Said>>,
}

type Said = Arc<StdMutex<Vec<Item>>>;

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

    fn report(&self) -> BoxFuture<'_, Option<String>> {
        let report = "Mock load-test provider is available in development builds.";
        Box::pin(async move { Some(report.into()) })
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
            let state = State::new(&model, &config.provider_options.unwrap_or_default());
            let mode = config.mode.unwrap_or_else(|| DEFAULT_MODE.into());
            let metadata = json!({ "model": model, "modeId": mode, "cwd": cwd });
            let id = resume.map(|session| session.id);
            let id = id.unwrap_or_else(|| Uuid::new_v4().to_string());
            let said = Arc::clone(lock(&self.said).entry(id.clone()).or_default());
            let (sender, events) = mpsc::channel(256);
            Ok(Opened {
                session: Session {
                    id,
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
                    events: sender,
                    state: Mutex::new(state),
                    said,
                }),
            })
        })
    }

    /// It does not read them, and neither does Paseo's.
    fn takes_instructions(&self) -> bool {
        true
    }

    fn earlier(&self, _: Search) -> BoxFuture<'_, Result<Option<Vec<Earlier>>, ProviderError>> {
        Box::pin(async { Ok(Some(vec![])) })
    }

    /// Any name will do, and as in Paseo, nothing is known of the conversation then.
    fn past<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Option<Past>, ProviderError>> {
        Box::pin(async { Ok(Some(Past::default())) })
    }

    fn replay<'a>(
        &'a self,
        session: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Past, ProviderError>> {
        let said = lock(&self.said).get(session).map(|said| lock(said).clone());
        let rows = said.unwrap_or_default().into_iter();
        let rows = rows.map(|item| Row { item, at: None }).collect();
        Box::pin(async {
            Ok(Past {
                rows,
                ..Past::default()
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
    web_servers: None,
    added_instructions: None,
};

struct Conversation {
    events: mpsc::Sender<Event>,
    state: Mutex<State>,
    said: Said,
}

fn lock<T>(shared: &StdMutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The name of a message of the user.
fn name(item: &Item) -> Option<&str> {
    match item {
        Item::UserMessage { message_id, .. } => message_id.as_deref(),
        _ => None,
    }
}

struct State {
    model: String,
    replies: Replies,
    /// Between two pieces of a streamed reply.
    pause: Duration,
    /// How many of the next messages fail.
    refused: u64,
    /// How many of the next additions to a turn fail.
    unsteered: u64,
    /// Why it never goes back to an earlier message.
    stays: Option<String>,
    turn: Option<Running>,
}

impl State {
    fn new(model: &str, options: &Map<String, Value>) -> Self {
        let text = |name: &str| options.get(name).and_then(Value::as_str).map(str::to_owned);
        let count = |name: &str| options.get(name).and_then(Value::as_u64);
        let texts = |name: &str| -> Option<Vec<String>> {
            let texts = options.get(name)?.as_array()?.iter();
            texts.map(|text| text.as_str().map(str::to_owned)).collect()
        };
        Self {
            model: model.into(),
            replies: Replies {
                streamed: text("mockStreamingAssistantResponse"),
                next: texts("mockAssistantResponses").unwrap_or_default(),
                settled: text("mockAssistantResponse"),
            },
            pause: count("mockStreamingAssistantIntervalMs")
                .filter(|pause| *pause >= 1)
                .map_or(DEFAULT_PAUSE, |pause| {
                    Duration::from_millis(pause.min(1_000))
                }),
            refused: count("mockPromptRejections").unwrap_or_default(),
            unsteered: count("mockSteerAmbiguousFailures").unwrap_or_default(),
            stays: text("mockRewindError"),
            turn: None,
        }
    }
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
        if let Some(turn) = self.state.get_mut().turn.take() {
            turn.task.abort();
        }
    }
}

impl Handle for Conversation {
    fn prompt<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let text = &*prompt.text();
            let mut state = self.state.lock().await;
            if state.refused > 0 {
                state.refused -= 1;
                return Err(ProviderError("Requested mock prompt rejection".into()));
            }
            let script = Script::of(text, turn, &mut state.replies);
            let request = match &script {
                Script::Ask(request) => Some(request.id.clone()),
                _ => None,
            };
            let out = Out::new(self.events.clone(), turn, Arc::clone(&self.said));
            let (copy, wait) = (out.clone(), delay(text));
            let (pace, pause) = (pace(&state.model), state.pause);
            let messages = prompt.ids.clone();
            let words = text.to_owned();
            let task = tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                if script != Script::Silence {
                    let name = Uuid::new_v4().to_string();
                    let named = What::Named {
                        messages,
                        name,
                        text: words,
                    };
                    copy.send(named).await;
                }
                play(copy, script, pace, pause).await;
            });
            state.turn = Some(Running { out, task, request });
            Ok(())
        })
    }

    fn can_steer(&self) -> bool {
        true
    }

    fn steer<'a>(
        &'a self,
        turn: &'a str,
        _prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<bool, ProviderError>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            let runs = state.turn.as_ref().is_some_and(|current| {
                current.out.turn == turn
                    && (current.request.is_some() || !current.task.is_finished())
            });
            if runs && state.unsteered > 0 {
                state.unsteered -= 1;
                let error = "Requested mock steer transport failure";
                return Err(ProviderError(error.into()));
            }
            Ok(runs)
        })
    }

    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            if let Some(Running { out, task, .. }) = state.turn.take_if(|now| now.out.turn == turn)
            {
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
    ) -> BoxFuture<'a, Result<Option<Prompt>, ProviderError>> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            let asked = state
                .turn
                .take_if(|now| now.request.as_deref() == Some(request));
            let Some(Running { out, .. }) = asked else {
                return Err(ProviderError(format!("Nothing waits for {request}")));
            };
            out.complete(0, 0, 0).await;
            // Paseo tells clients about the answer only after the turn that it ends.
            let (request, answer) = (request.to_owned(), answer.clone());
            out.send(What::Answered { request, answer }).await;
            Ok(None)
        })
    }

    fn rewind<'a>(
        &'a self,
        message: &'a str,
        extent: Extent,
    ) -> BoxFuture<'a, Result<Rewound, ProviderError>> {
        Box::pin(async move {
            if let Some(error) = &self.state.lock().await.stays {
                return Err(ProviderError(error.clone()));
            }
            let mut said = lock(&self.said);
            let Some(place) = said.iter().position(|item| name(item) == Some(message)) else {
                return Err(ProviderError(format!(
                    "Mock rewind target {message} was not found in session history"
                )));
            };
            if extent == Extent::Files {
                return Ok(Rewound::default());
            }
            said.truncate(place);
            Ok(Rewound {
                cut: Some(Cut::AtTarget),
                saved: None,
            })
        })
    }

    fn messages(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>> {
        let said = lock(&self.said);
        let names = said.iter().filter_map(name).map(str::to_owned).collect();
        Box::pin(async move { Ok(names) })
    }

    fn commands(&self) -> BoxFuture<'_, Result<Option<Vec<Command>>, ProviderError>> {
        let command = Command {
            name: "mock".into(),
            description: "Reply without starting a turn".into(),
            argument_hint: "handled-command".into(),
            kind: Some(CommandKind::Command),
        };
        Box::pin(async { Ok(Some(vec![command])) })
    }

    fn aside<'a>(&'a self, text: &'a str) -> Option<BoxFuture<'a, Option<String>>> {
        let answer = async { Some("Mock command handled".into()) };
        (text == "/mock handled-command").then(|| Box::pin(answer) as _)
    }

    /// Takes any mode, model and thinking level, as Paseo's does.
    fn change<'a>(&'a self, change: &'a Change) -> BoxFuture<'a, Result<Changed, ProviderError>> {
        Box::pin(async move {
            match change {
                Change::Options(options) => refuse_fixed_options(ID, options.keys())?,
                Change::Model(model) => {
                    let model = model.as_deref().unwrap_or(DEFAULT_MODEL);
                    self.state.lock().await.model = model.into();
                }
                Change::Mode(_) | Change::Thinking(_) => {}
            }
            Ok(Changed::default())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn any_conversation_can_be_imported_and_none_is_listed() {
        let mock = Mock::default();
        let past = mock.past("saved", "/").await.unwrap();
        assert_eq!(past, Some(Past::default()));
        let listed = mock.earlier(Search::default()).await.unwrap();
        assert_eq!(listed, Some(vec![]));
    }
}
