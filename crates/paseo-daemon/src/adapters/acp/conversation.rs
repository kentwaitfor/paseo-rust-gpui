//! What an agent's messages mean for the conversation. Nothing here waits or sends.

use std::time::Instant;

use indexmap::IndexMap;
use paseo_core::agents::{Answer, Command, CommandKind, Mode, Outcome, Prompt, Saved, Usage};
use paseo_core::timeline::{Item, Task, ToolStatus};
use serde_json::{Value, json};
use uuid::Uuid;

use super::offer::{MODE, MODEL, Offer, THINKING};
use super::requests::{chosen, is_choice, request};
use super::server::ended_in_turn;
use super::tools::{Commands, Tool, plain};
use crate::adapters::child::Refusal;
use crate::adapters::program::End;
use crate::providers::{Event, ProviderError, What, own_names};

/// What follows from a message.
#[derive(Debug, Default, PartialEq)]
pub struct Happened {
    pub events: Vec<Event>,
    /// Answers for the agent, each with the id of its request.
    pub answers: Vec<(Value, Value)>,
}

/// What the agent works with now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Current {
    pub mode: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
}

struct Turn {
    id: String,
    /// The number of the request whose answer ends it.
    number: u64,
}

/// A request that the user has not answered.
struct Asked {
    id: Value,
    options: Value,
    /// Empty if it came between turns.
    turn: String,
    tool: String,
}

/// A message of the user that the agent sends piece by piece.
#[derive(Default)]
struct Pending {
    id: Option<String>,
    text: String,
}

/// What a message can begin with, as far as the agent told.
#[derive(Debug, Clone, Default)]
pub struct Known {
    pub all: Vec<Command>,
    pub at: Option<Instant>,
    /// Nothing more will come.
    pub whole: bool,
}

#[derive(Default)]
pub struct Conversation {
    /// `None` until the agent named the conversation.
    session: Option<String>,
    /// What came before that.
    early: Vec<Value>,
    /// The agent repeats an earlier conversation, which the daemon has already.
    pub replaying: bool,
    /// What it repeats.
    repeated: Vec<Item>,
    /// The names of the agent's tool servers.
    servers: Vec<String>,
    /// Requests are answered with yes at once.
    pub accepts: bool,
    pub offer: Offer,
    pub current: Current,
    pub known: Known,
    /// Told with the first turn: how the conversation can be opened again.
    pub saved: Option<Saved>,
    turn: Option<Turn>,
    tools: IndexMap<String, Tool>,
    asked: IndexMap<String, Asked>,
    /// Names the message that the agent writes, if it does not do that itself.
    message: Option<String>,
    user: Option<Pending>,
    usage: Option<Usage>,
    happened: Happened,
}

impl Conversation {
    pub fn new(servers: Vec<String>, accepts: bool, current: Current) -> Self {
        Self {
            servers,
            accepts,
            current,
            ..Self::default()
        }
    }

    /// What happened since the last time.
    pub fn take(&mut self) -> Happened {
        std::mem::take(&mut self.happened)
    }

    pub fn turn(&self) -> Option<&str> {
        self.turn.as_ref().map(|turn| &*turn.id)
    }

    /// Whether a turn runs or a request waits for its answer.
    pub fn is_busy(&self) -> bool {
        self.turn.is_some() || !self.asked.is_empty()
    }

    pub fn session(&self) -> &str {
        self.session.as_deref().unwrap_or_default()
    }

    fn say(&mut self, what: What) {
        let turn = self.turn().unwrap_or_default().to_owned();
        self.happened.events.push(Event { turn, what });
    }

    fn show(&mut self, item: Item) {
        if self.replaying {
            self.repeated.push(item);
        } else {
            self.say(What::Item(item));
        }
    }

    pub fn repeated(&mut self) -> Vec<Item> {
        std::mem::take(&mut self.repeated)
    }

    /// The agent goes on with this conversation. It may repeat it first.
    pub fn resume(&mut self, session: &str) {
        self.session = Some(session.into());
        self.replaying = true;
    }

    /// The conversation is open. `answer` is what the agent says about it.
    pub fn opened(&mut self, answer: &Value, commands: &Commands) {
        self.end_user_message();
        self.replaying = false;
        self.offer = Offer::new(answer);
        let first = |value: Option<&str>| value.map(str::to_owned);
        if let Some(mode) = first(self.offer.first_mode()) {
            self.current.mode = Some(mode);
        }
        self.current.model = first(self.offer.first_model());
        if let Some(level) = first(self.offer.current(THINKING)) {
            self.current.thinking = Some(level);
        }
        if self.session.is_none() {
            self.session = Some(answer["sessionId"].as_str().unwrap_or_default().into());
            for update in std::mem::take(&mut self.early) {
                self.update(update, commands);
            }
        }
    }

    /// A `session/update`.
    pub fn update(&mut self, params: Value, commands: &Commands) {
        let Some(session) = &self.session else {
            self.early.push(params);
            return;
        };
        if params["sessionId"] != **session {
            return;
        }
        let update = &params["update"];
        let kind = update["sessionUpdate"].as_str().unwrap_or_default();
        if kind == "user_message_chunk" {
            self.user_message(update);
            return;
        }
        self.end_user_message();
        if matches!(kind, "agent_thought_chunk" | "tool_call" | "plan") {
            self.message = None;
        }
        match kind {
            "agent_message_chunk" => {
                let text = plain(&update["content"]);
                if !text.is_empty() {
                    let id = update["messageId"].as_str().filter(|id| !id.is_empty());
                    let id = self.message_id(id);
                    let message_id = Some(id);
                    self.show(Item::AssistantMessage { text, message_id });
                }
            }
            "agent_thought_chunk" => {
                let text = plain(&update["content"]);
                if !text.is_empty() {
                    self.show(Item::Reasoning { text });
                }
            }
            "tool_call" | "tool_call_update" => self.tool(update, kind == "tool_call", commands),
            "plan" => {
                let entries = update["entries"].as_array().into_iter().flatten();
                let task = |entry: &Value| Task {
                    id: None,
                    text: entry["content"].as_str().unwrap_or_default().into(),
                    status: entry["status"].as_str().map(Into::into),
                    completed: entry["status"] == "completed",
                    active_form: None,
                };
                let items = entries.map(task).collect();
                self.show(Item::Todo { items });
            }
            "current_mode_update" => {
                if let Some(mode) = update["currentModeId"].as_str() {
                    self.current.mode = Some(mode.into());
                    self.say(What::Mode(mode.into()));
                }
            }
            "config_option_update" => self.options(&update["configOptions"]),
            "session_info_update" => {
                if let Some(title) = update.get("title") {
                    let title = title.as_str().map(str::trim);
                    let title = title.filter(|title| !title.is_empty());
                    self.fact("title", json!(title));
                }
                if let Some(at) = update.get("updatedAt") {
                    self.fact("updatedAt", at.clone());
                }
            }
            "usage_update" => {
                let whole = |value: &Value| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64);
                let size = whole(&update["size"]).filter(|size| *size > 0);
                if let (Some(size), Some(used)) = (size, whole(&update["used"])) {
                    self.say(What::Used(Usage {
                        context_window_max_tokens: Some(size),
                        context_window_used_tokens: Some(used),
                        ..self.usage.unwrap_or_default()
                    }));
                }
            }
            "available_commands_update" => self.commands(&update["availableCommands"]),
            _ => tracing::debug!(kind, "an ACP agent sent an unknown update"),
        }
    }

    fn fact(&mut self, name: &str, value: Value) {
        self.say(What::Fact {
            name: name.into(),
            value,
        });
    }

    fn message_id(&mut self, given: Option<&str>) -> String {
        if let Some(id) = given {
            self.message = None;
            return id.into();
        }
        let new = || Uuid::new_v4().to_string();
        self.message.get_or_insert_with(new).clone()
    }

    fn user_message(&mut self, update: &Value) {
        self.message = None;
        if update["_meta"]["hideFromScrollback"] == true {
            self.end_user_message();
            return;
        }
        // The daemon has the message of its own turn already.
        let text = plain(&update["content"]);
        if self.turn.is_some() || text.is_empty() {
            return;
        }
        let id = update["messageId"].as_str().map(str::to_owned);
        let before = self.user.as_ref().and_then(|user| user.id.as_ref());
        if before.is_some() && id.is_some() && before != id.as_ref() {
            self.end_user_message();
        }
        let user = self.user.get_or_insert_default();
        user.id = user.id.take().or(id);
        user.text.push_str(&text);
    }

    fn end_user_message(&mut self) {
        if let Some(Pending { id, text }) = self.user.take() {
            self.show(Item::UserMessage {
                text,
                message_id: id,
                client_message_id: None,
                images: vec![],
            });
        }
    }

    fn tool(&mut self, update: &Value, is_new: bool, commands: &Commands) {
        let id = update["toolCallId"].as_str().unwrap_or_default();
        let before = self.tools.get(id).filter(|_| !is_new);
        let tool = Tool::new(id, update, before, &self.servers);
        let shown = tool.shown(commands);
        self.tools.insert(id.into(), tool);
        if matches!(update["status"].as_str(), Some("completed" | "failed")) {
            self.cancel_requests(|asked| asked.tool == id);
        }
        self.show(Item::ToolCall(Box::new(shown)));
    }

    fn commands(&mut self, commands: &Value) {
        let commands = commands.as_array().into_iter().flatten();
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let command = |command: &Value| Command {
            name: text(&command["name"]),
            description: text(&command["description"]),
            argument_hint: text(&command["input"]["hint"]),
            kind: Some(CommandKind::Command),
        };
        self.known.all = commands.map(command).collect();
        self.known.at = Some(Instant::now());
        // An agent can tell its commands little by little, but nobody tells nothing twice.
        self.known.whole |= self.known.all.is_empty();
    }

    /// The agent changed its options by itself.
    fn options(&mut self, options: &Value) {
        let modes = self.offer.modes();
        self.offer.update(options);
        let mode = self.offer.mode_after(self.current.mode.as_deref());
        if let Some(mode) = mode {
            self.current.mode = Some(mode.clone());
            self.say(What::Mode(mode));
            self.tell_modes(&modes);
        }
        if let Some(model) = self.offer.current(MODEL).map(str::to_owned) {
            self.current.model = Some(model.clone());
            self.say(What::Model {
                id: model,
                settings: super::settings(),
            });
        }
        if let Some(level) = self.offer.current(THINKING).map(str::to_owned) {
            self.current.thinking = Some(level.clone());
            self.say(What::Thinking(Some(level)));
        }
    }

    fn tell_modes(&mut self, before: &[Mode]) {
        let modes = self.offer.modes();
        if modes != before {
            self.say(What::Modes(modes));
        }
    }

    /// The agent took a new value of one of its options, and says how all of them are now.
    pub fn set_option(&mut self, category: &str, option: &str, value: &str, answer: &Value) {
        let modes = self.offer.modes();
        // Some agents only say yes. Then what they told before is no longer right.
        let told = answer["configOptions"].is_array();
        if told {
            self.offer.update(&answer["configOptions"]);
        }
        let now = self.offer.value_of(option).filter(|_| told);
        let value = Some(now.unwrap_or(value).to_owned());
        match category {
            MODE => self.current.mode = value,
            MODEL => self.current.model = value,
            _ => self.current.thinking = value,
        }
        if told && category != THINKING {
            let level = self.offer.current(THINKING).map(str::to_owned);
            // Another model can have no levels at all.
            if level.is_some() || category == MODEL {
                self.current.thinking = level;
            }
        }
        if category == MODE {
            self.tell_modes(&modes);
        }
    }

    /// `session/request_permission`. `id` is the agent's own name for it.
    pub fn ask(&mut self, id: Value, params: &Value) {
        let options = &params["options"];
        if self.accepts && !is_choice(options) {
            let yes = Answer::Allow {
                selected_action_id: None,
                updated_input: None,
                updated_permissions: None,
            };
            if let Some(option) = chosen(options, &yes) {
                tracing::info!(option, "a request of an ACP agent is accepted by itself");
                self.happened.answers.push((id, selected(Some(&option))));
                return;
            }
        }
        let asked = &params["toolCall"];
        let tool_id = asked["toolCallId"].as_str().unwrap_or_default();
        let new;
        let tool = match self.tools.get(tool_id) {
            Some(tool) => tool,
            None => {
                new = Tool::new(tool_id, asked, None, &self.servers);
                &new
            }
        };
        let name = Uuid::new_v4().to_string();
        let request = Box::new(request(&name, params, tool));
        let asked = Asked {
            id,
            options: options.clone(),
            turn: self.turn().unwrap_or_default().into(),
            tool: tool_id.into(),
        };
        self.asked.insert(name, asked);
        self.say(What::Asked(request));
    }

    pub fn answer(&mut self, request: &str, answer: &Answer) -> Result<(), ProviderError> {
        let missing =
            || ProviderError(format!("No pending permission request with id '{request}'"));
        let asked = self.asked.get(request).ok_or_else(missing)?;
        let option = chosen(&asked.options, answer);
        let (selected_action, behavior) = match answer {
            Answer::Allow {
                selected_action_id, ..
            } => (selected_action_id, "allow"),
            Answer::Deny {
                selected_action_id, ..
            } => (selected_action_id, "deny"),
        };
        if let (Some(action), None) = (selected_action, &option) {
            return Err(ProviderError(format!(
                "ACP permission action '{action}' does not exist or does not match '{behavior}' \
                 behavior"
            )));
        }
        self.settle(request, option.as_deref(), answer.clone());
        Ok(())
    }

    fn settle(&mut self, request: &str, option: Option<&str>, answer: Answer) {
        let Some(asked) = self.asked.shift_remove(request) else {
            return;
        };
        self.happened.answers.push((asked.id, selected(option)));
        self.happened.events.push(Event {
            turn: asked.turn,
            what: What::Answered {
                request: request.into(),
                answer,
            },
        });
    }

    pub fn cancel_all_requests(&mut self) {
        self.cancel_requests(|_| true);
    }

    fn cancel_requests(&mut self, which: impl Fn(&Asked) -> bool) {
        let all = self.asked.iter().filter(|(_, asked)| which(asked));
        let all: Vec<_> = all.map(|(request, _)| request.clone()).collect();
        for request in all {
            self.settle(
                &request,
                None,
                Answer::too_late("Permission request canceled"),
            );
        }
    }

    /// A turn that ends with the answer to the request with this number.
    pub fn begin(&mut self, turn: &str, number: u64, prompt: &Prompt) {
        self.end_user_message();
        self.message = None;
        self.repeated.clear();
        let id = turn.into();
        self.turn = Some(Turn { id, number });
        if let Some(saved) = self.saved.take() {
            self.say(What::Saved(saved));
        }
        for named in own_names(prompt) {
            self.say(named);
        }
    }

    /// The agent never got the turn's message.
    pub fn abandon(&mut self) {
        self.turn = None;
    }

    /// The answer to the request with this number.
    pub fn finished(
        &mut self,
        number: u64,
        answer: Result<Value, Refusal>,
        details: Option<String>,
        commands: &Commands,
    ) {
        if self.turn.as_ref().is_none_or(|turn| turn.number != number) {
            return;
        }
        let answer = match answer {
            Ok(answer) => answer,
            Err(Refusal::Refused { code, message }) => {
                self.end(Outcome::Failed {
                    error: message,
                    code: Some(code.to_string()),
                    details,
                });
                return;
            }
            Err(refusal) => {
                let error = super::server::failed(refusal).0;
                self.end(Outcome::Failed {
                    error,
                    code: None,
                    details: None,
                });
                return;
            }
        };
        let used = &answer["usage"];
        if used.is_object() {
            self.usage = Some(Usage {
                input_tokens: used["inputTokens"].as_u64(),
                output_tokens: used["outputTokens"].as_u64(),
                cached_input_tokens: used["cachedReadTokens"].as_u64(),
                ..Usage::default()
            });
        }
        if answer["stopReason"] == "cancelled" {
            self.cancel_tools(commands);
            self.end(Outcome::Canceled {
                reason: "Interrupted".into(),
            });
        } else {
            self.end(Outcome::Completed {
                usage: self.usage,
                metrics: vec![],
            });
        }
    }

    /// The agent did not stop the turn and was ended for it.
    pub fn stopped_by_force(&mut self, turn: &str, commands: &Commands) {
        if self.turn() == Some(turn) {
            self.cancel_tools(commands);
            self.end(Outcome::Canceled {
                reason: "Interrupted after cancel timeout".into(),
            });
        }
        self.tools.clear();
    }

    /// The program is gone.
    pub fn lost(&mut self, end: &End, commands: &Commands) {
        if self.turn.is_some() {
            self.cancel_tools(commands);
            self.end(Outcome::Failed {
                error: ended_in_turn(end),
                code: None,
                details: Some(end.words.clone()).filter(|words| !words.is_empty()),
            });
        }
    }

    fn end(&mut self, outcome: Outcome) {
        self.end_user_message();
        let turn = self.turn().unwrap_or_default().to_owned();
        // The daemon takes back every request when a turn goes wrong. The agent must not wait for
        // one that nobody can answer any more.
        let all = !matches!(outcome, Outcome::Completed { .. });
        self.cancel_requests(|asked| all || asked.turn == turn);
        self.say(What::Ended(outcome));
        self.turn = None;
        self.message = None;
    }

    fn cancel_tools(&mut self, commands: &Commands) {
        let shown = self.tools.values().map(|tool| tool.shown(commands));
        let running = shown.filter(|tool| tool.status == ToolStatus::Running);
        let running: Vec<_> = running.collect();
        for mut tool in running {
            tool.status = ToolStatus::Canceled;
            self.say(What::Item(Item::ToolCall(Box::new(tool))));
        }
    }
}

fn selected(option: Option<&str>) -> Value {
    match option {
        Some(option) => json!({ "outcome": { "outcome": "selected", "optionId": option } }),
        None => json!({ "outcome": { "outcome": "cancelled" } }),
    }
}
