//! What Antigravity's messages mean for the conversation. Nothing here waits or sends.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use paseo_core::agents::{
    Action, Answer, Choice, Command, CommandKind, Mode, Outcome, Prompt, Request, RequestKind,
    Setting, Thinking, Usage,
};
use paseo_core::timeline::{Item, Task, ToolStatus};
use serde_json::{Map, Value, json};

use super::setup::{ASKS, FULL_ACCESS, decorated};
use super::subagents::Subagents;
use super::tools::Tool;
use super::{ID, failure};
use crate::adapters::acp::form::{self, Form};
use crate::adapters::acp::offer::{MODEL, Offer, THINKING};
use crate::adapters::acp::requests::chosen;
use crate::adapters::child::Refusal;
use crate::providers::{Event, ProviderError, What, own_names};

/// How long after its last words a turn is over that went on in the background.
const SETTLED: Duration = Duration::from_millis(500);
/// The same when Antigravity did not say that its last words were the last.
const QUIET: Duration = Duration::from_secs(120);

/// The commands of Antigravity itself. It lists the user's skills together with them.
const COMMANDS: [&str; 9] = [
    "goal", "compact", "schedule", "browser", "plan", "grill-me", "teamwork", "learn", "boost",
];

/// What follows from a message.
#[derive(Debug, Default, PartialEq)]
pub struct Happened {
    pub events: Vec<Event>,
    /// Answers for the agent, each with the id of its request.
    pub answers: Vec<(Value, Value)>,
    /// A message that can be sent now, with the number for its request.
    pub next: Option<(u64, Value)>,
}

/// What the agent works with now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub mode: Option<String>,
    pub modes: Vec<Mode>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub settings: Vec<Setting>,
    /// What the settings are set to.
    pub options: Map<String, Value>,
}

/// What an earlier conversation repeats is for.
#[derive(Debug, Clone, Default, PartialEq)]
enum Replay {
    #[default]
    Over,
    /// The daemon has it already.
    Skipped,
    /// The daemon wants to read it.
    Read(Vec<Item>),
}

/// What the agent said since it answered the last message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reply {
    Nothing,
    Begun,
    Settled,
    /// Complete, but it left tools open.
    SettledWithTools,
}

struct Turn {
    id: String,
    /// The number of the request that waits for an answer.
    asked: Option<u64>,
    /// Messages that were added to the turn. They go to the agent one after another.
    waiting: VecDeque<(u64, Value)>,
    /// The turn's first message is answered, but its tools still run.
    deferred: bool,
    /// The user stopped it.
    stopping: bool,
    reply: Reply,
    /// The last thing in the turn, if that is a message of the agent.
    last: Option<String>,
}

struct Shown {
    tool: Tool,
    /// Whether the user can see it as a tool.
    visible: bool,
    /// Began in front of the user, not in what an earlier conversation repeats.
    live: bool,
}

/// A request that the user has not answered.
struct Asked {
    id: Value,
    about: About,
    /// Empty if it came between turns.
    turn: String,
}

enum About {
    /// Whether a tool may run, with the answers that the agent takes.
    Tool(Value),
    Form(Form),
}

/// The message that the agent writes piece by piece.
struct Message {
    kind: &'static str,
    id: String,
    /// Whether the agent named it.
    named: bool,
    text: String,
}

#[derive(Default)]
pub struct Conversation {
    session: String,
    replay: Replay,
    /// When the agent last repeated something.
    pub repeated_at: Option<Instant>,
    /// The names of the agent's tool servers.
    servers: Vec<String>,
    pub offer: Offer,
    pub commands: Option<Vec<Command>>,
    /// The daemon allows every tool by itself. Only counts in the mode [`ASKS`].
    allows_all: bool,
    turn: Option<Turn>,
    tools: IndexMap<String, Shown>,
    /// Tools that ended because the user stopped the turn. Nothing that comes later about them counts.
    canceled: HashSet<String>,
    compacting: HashSet<String>,
    asked: IndexMap<String, Asked>,
    /// How many forms the agent asked the user to fill in.
    forms: u64,
    message: Option<Message>,
    /// How many messages the daemon named.
    messages: u64,
    usage: Usage,
    settle_at: Option<Instant>,
    /// `None` as long as nobody follows the helpers.
    subagents: Option<Subagents>,
    happened: Happened,
}

impl Conversation {
    pub fn new(servers: Vec<String>) -> Self {
        Self {
            servers,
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

    pub fn session(&self) -> &str {
        &self.session
    }

    /// When [`Self::settle`] wants to be called.
    pub fn settle_at(&self) -> Option<Instant> {
        self.settle_at
    }

    /// The tools that clients see so far.
    pub fn tools(&self) -> Vec<Tool> {
        let visible = self.tools.values().filter(|one| one.visible);
        visible.map(|one| one.tool.clone()).collect()
    }

    /// Follows the helpers of the agent from now on.
    pub fn follow(&mut self, subagents: Option<Subagents>) {
        self.subagents = subagents;
    }

    /// When [`Self::work`] wants to be called.
    pub fn work_at(&self) -> Option<Instant> {
        self.subagents.as_ref()?.work_at()
    }

    /// Looks what the helpers do.
    pub fn work(&mut self, now: Instant) {
        if self.work_at().is_some_and(|at| at <= now) {
            self.with_subagents(|subagents| subagents.work(now));
        }
    }

    /// Nobody needs the helpers any more.
    pub fn leave_subagents(&mut self) {
        self.with_subagents(Subagents::close);
    }

    fn with_subagents(&mut self, act: impl FnOnce(&mut Subagents)) {
        let Some(subagents) = &mut self.subagents else {
            return;
        };
        act(subagents);
        for what in subagents.take() {
            self.say(what);
        }
    }

    fn say(&mut self, what: What) {
        let turn = self.turn().unwrap_or_default().to_owned();
        self.happened.events.push(Event { turn, what });
    }

    fn show(&mut self, item: Item) {
        match &mut self.replay {
            Replay::Over => self.say(What::Item(item)),
            Replay::Skipped => {}
            Replay::Read(items) => add(items, item),
        }
    }

    /// The agent goes on with this conversation. It repeats it first. `read` if somebody wants to
    /// know what it says then.
    pub fn resume(&mut self, session: &str, read: bool) {
        self.session = session.into();
        self.replay = match read {
            true => Replay::Read(vec![]),
            false => Replay::Skipped,
        };
    }

    /// The conversation is open. `replayed` if the agent does not repeat anything from now on.
    pub fn opened(&mut self, answer: &Value, replayed: bool) {
        if let Some(session) = answer["sessionId"].as_str() {
            self.session = session.into();
        }
        self.offer = Offer::new(answer);
        if replayed && self.replay == Replay::Skipped {
            self.replay = Replay::Over;
            self.message = None;
        }
    }

    /// Everything that an earlier conversation repeated.
    pub fn read(&mut self) -> Vec<Item> {
        match std::mem::take(&mut self.replay) {
            Replay::Read(items) => items,
            _ => vec![],
        }
    }

    pub fn state(&self) -> State {
        let settings = self.offer.others().filter_map(setting).collect();
        let options = self.offer.others().filter_map(|option| {
            let name = option["id"].as_str()?;
            Some((name.to_owned(), option["currentValue"].clone()))
        });
        let own = |value: Option<&str>| value.map(str::to_owned);
        let mode = match self.allows_all() {
            true => Some(FULL_ACCESS),
            false => self.offer.first_mode(),
        };
        State {
            mode: own(mode),
            modes: decorated(self.offer.modes()),
            model: own(self.offer.current(MODEL)),
            thinking: own(self.offer.current(THINKING)),
            settings,
            options: options.collect(),
        }
    }

    fn allows_all(&self) -> bool {
        self.allows_all && self.offer.first_mode() == Some(ASKS)
    }

    pub fn allow_all(&mut self, all: bool) {
        self.allows_all = all;
    }

    /// Whether something goes on that must not change between asking and allowing halfway.
    pub fn is_busy(&self) -> bool {
        self.turn.is_some() || !self.asked.is_empty()
    }

    /// How hard the present model can think.
    pub fn levels(&self) -> (Vec<Thinking>, Option<String>) {
        let (mut all, usual) = self.offer.model_levels();
        for level in &mut all {
            level.description = None;
            level.default = None;
            level.metadata.clear();
        }
        (all, usual)
    }

    /// Tells what the agent changed by itself.
    fn tell(&mut self, before: &State) {
        // The agent left the mode, so it asks again, also when it comes back to it.
        self.allows_all = self.allows_all();
        let now = self.state();
        if now.modes != before.modes {
            self.say(What::Modes(now.modes));
        }
        let changed = now.model != before.model || now.settings != before.settings;
        if now.mode != before.mode
            && let Some(mode) = now.mode
        {
            self.say(What::Mode(mode));
        }
        if let Some(id) = now.model.filter(|_| changed) {
            let settings = now.settings;
            self.say(What::Model { id, settings });
        }
        if now.thinking != before.thinking {
            self.say(What::Thinking(now.thinking));
        }
        if now.options != before.options {
            self.say(What::Options(now.options));
        }
    }

    /// Tells everything that the program works with, also what nobody chose. The daemon asks for the
    /// same when it opens the conversation again.
    pub fn tell_state(&mut self) {
        let now = self.state();
        if let Some(id) = now.model {
            let settings = now.settings;
            self.say(What::Model { id, settings });
        }
        // Paseo notes how hard the model thinks only when something changes.
        if !now.options.is_empty() {
            self.say(What::Options(now.options));
        }
    }

    /// A `session/update`.
    pub fn update(&mut self, params: &Value, now: Instant) {
        if params["sessionId"] != *self.session {
            return;
        }
        let update = &params["update"];
        let kind = update["sessionUpdate"].as_str().unwrap_or_default();
        let is_history = matches!(
            kind,
            "user_message_chunk"
                | "agent_message_chunk"
                | "agent_thought_chunk"
                | "tool_call"
                | "tool_call_update"
                | "plan"
                | "compaction_update"
        );
        if is_history && self.replay != Replay::Over {
            self.repeated_at = Some(now);
        }
        match kind {
            "user_message_chunk" if self.replay == Replay::Over => self.message = None,
            "user_message_chunk" => self.chunk("user_message_chunk", update, now),
            "agent_message_chunk" => self.chunk("agent_message_chunk", update, now),
            "agent_thought_chunk" => self.chunk("agent_thought_chunk", update, now),
            "tool_call" | "tool_call_update" => self.tool(update, kind == "tool_call", now),
            "plan" => {
                self.message = None;
                self.last(None);
                let entries = update["entries"].as_array().into_iter().flatten();
                let task = |(at, entry): (usize, &Value)| Task {
                    id: Some(at.to_string()),
                    text: entry["content"].as_str().unwrap_or_default().into(),
                    status: entry["status"].as_str().map(Into::into),
                    completed: entry["status"] == "completed",
                    active_form: None,
                };
                let items = entries.enumerate().map(task).collect();
                self.show(Item::Todo { items });
            }
            "available_commands_update" => {
                let commands = update["availableCommands"].as_array();
                self.commands = Some(commands.into_iter().flatten().map(command).collect());
            }
            "current_mode_update" => {
                if let Some(mode) = update["currentModeId"].as_str() {
                    let before = self.state();
                    self.offer.set_mode(mode);
                    self.tell(&before);
                }
            }
            "config_option_update" => {
                let before = self.state();
                self.offer.update(&update["configOptions"]);
                self.tell(&before);
            }
            "usage_update" => self.used(update, now),
            "compaction_update" => self.compaction(update, now),
            _ => tracing::debug!(kind, "Antigravity sent an unknown update"),
        }
    }

    fn chunk(&mut self, kind: &'static str, update: &Value, now: Instant) {
        // Another kind of message ends the one before, whatever is in it.
        self.message = self.message.take().filter(|message| message.kind == kind);
        if update["content"]["type"] != "text" {
            return;
        }
        let text = update["content"]["text"].as_str().unwrap_or_default();
        let given = update["messageId"].as_str().filter(|id| !id.is_empty());
        let goes_on = |message: &Message| match given {
            Some(id) => message.named && message.id == id,
            None => !message.named,
        };
        if !self.message.as_ref().is_some_and(goes_on) {
            let id = given.map(str::to_owned).unwrap_or_else(|| {
                self.messages += 1;
                format!("{kind}:{}", self.messages)
            });
            self.message = Some(Message {
                kind,
                id,
                named: given.is_some(),
                text: String::new(),
            });
        }
        let Some(message) = &mut self.message else {
            return;
        };
        message.text.push_str(text);
        let (id, whole) = (message.id.clone(), message.text.clone());
        let text = text.to_owned();
        let is_answer = kind == "agent_message_chunk";
        self.last(is_answer.then_some(whole));
        self.show(match kind {
            "agent_message_chunk" => Item::AssistantMessage {
                text,
                message_id: Some(id),
            },
            "agent_thought_chunk" => Item::Reasoning { text },
            _ => Item::UserMessage {
                text,
                message_id: Some(id),
                client_message_id: None,
                images: vec![],
            },
        });
        if let Some(turn) = self.answered_turn() {
            if is_answer {
                turn.reply = Reply::Begun;
            } else if turn.reply != Reply::Begun {
                turn.reply = Reply::Nothing;
            }
            self.schedule(now);
        }
    }

    /// Notes what the turn's last words are, if it is a turn's.
    fn last(&mut self, text: Option<String>) {
        if self.replay == Replay::Over
            && let Some(turn) = &mut self.turn
        {
            turn.last = text;
        }
    }

    /// The turn, if the agent answered every message in it that it got so far.
    fn answered_turn(&mut self) -> Option<&mut Turn> {
        self.turn
            .as_mut()
            .filter(|turn| turn.deferred && turn.asked.is_none())
    }

    fn used(&mut self, update: &Value, now: Instant) {
        let whole = |name: &str| update[name].as_u64();
        self.usage.context_window_used_tokens = whole("used");
        self.usage.context_window_max_tokens = whole("size");
        let in_dollars = update["cost"]["currency"] == "USD";
        let cost = update["cost"]["amount"].as_f64();
        self.usage.total_cost_usd = cost.filter(|_| in_dollars);
        self.say(What::Used(self.usage));
        let has_tools = self.waits_for_tools();
        if let Some(turn) = self.answered_turn()
            && turn.reply == Reply::Begun
        {
            turn.reply = match has_tools {
                true => Reply::SettledWithTools,
                false => Reply::Settled,
            };
            self.schedule(now);
        }
    }

    fn compaction(&mut self, update: &Value, now: Instant) {
        let id = update["compactionId"].as_str().unwrap_or_default();
        let done = update["status"] == "completed";
        if done {
            self.compacting.remove(id);
        } else {
            self.compacting.insert(id.into());
        }
        self.show(compaction(id, done));
        self.schedule(now);
    }

    fn waits_for_tools(&self) -> bool {
        let mut tools = self.tools.values();
        tools.any(|one| one.live && one.visible && one.tool.is_open() && one.tool.is_awaited())
    }

    fn tool(&mut self, update: &Value, is_new: bool, now: Instant) {
        let id = update["toolCallId"].as_str().unwrap_or_default();
        if matches!(update["status"].as_str(), Some("completed" | "failed")) {
            // The agent does not need an answer any more.
            self.take_back(&request_id(id));
        }
        if is_new {
            self.canceled.remove(id);
        } else if self.canceled.contains(id) {
            return;
        }
        let before = self.tools.get(id);
        let waited = before.is_some_and(|one| one.live && one.visible && one.tool.is_open());
        let was_visible = before.is_some_and(|one| one.visible);
        let is_known = before.is_some();
        let tool = Tool::new(id, update, before.map(|one| &one.tool));
        let live = self.replay == Replay::Over;
        let mut shown = Shown {
            visible: false,
            live,
            tool,
        };
        if shown.tool.is_of_another_agent() {
            self.tools.insert(id.into(), shown);
            return;
        }
        let observed = shown.tool.clone();
        let row = |shown: &Shown, servers| Item::ToolCall(Box::new(shown.tool.shown(servers)));
        match shown.tool.instead() {
            Some(instead) => {
                shown.visible = was_visible && !shown.tool.is_open();
                let own = shown.visible.then(|| row(&shown, &self.servers));
                self.tools.insert(id.into(), shown);
                if let Some(own) = own {
                    self.show(own);
                }
                if let Some(instead) = instead {
                    self.message = None;
                    self.last(None);
                    self.show(instead);
                }
            }
            None => {
                shown.visible = true;
                if is_new || (is_known && !was_visible) {
                    self.message = None;
                }
                self.last(None);
                let item = row(&shown, &self.servers);
                self.tools.insert(id.into(), shown);
                self.show(item);
            }
        }
        self.with_subagents(|subagents| subagents.tool(&observed, now));
        let after = self.tools.get(id).filter(|one| one.tool.is_awaited());
        let waits = after.is_some_and(|one| one.live && one.visible && one.tool.is_open());
        if waited != waits
            && after.is_some()
            && let Some(turn) = self.turn.as_mut().filter(|turn| turn.deferred)
        {
            if waits || turn.reply == Reply::SettledWithTools {
                turn.reply = Reply::Nothing;
            }
            self.schedule(now);
        }
    }

    /// `session/request_permission`. `id` is the agent's own name for it.
    pub fn ask(&mut self, id: Value, params: &Value, now: Instant) {
        if self.turn.as_ref().is_some_and(|turn| turn.stopping) {
            self.happened.answers.push((id, selected(None)));
            return;
        }
        let options = &params["options"];
        if self.allows_all()
            && params["sessionId"] == *self.session
            && let Some(option) = only_this_time(options)
        {
            self.happened.answers.push((id, selected(Some(option))));
            return;
        }
        let asked = &params["toolCall"];
        let tool_id = asked["toolCallId"].as_str().unwrap_or_default();
        let before = self.tools.get(tool_id).map(|one| &one.tool);
        let tool = Tool::new(tool_id, asked, before).shown(&self.servers);
        let name = request_id(tool_id);
        // The agent asks again, so nobody can answer the request before.
        self.take_back(&name);
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let action = |option: &Value| Action {
            id: text(&option["optionId"]),
            label: text(&option["name"]),
            behavior: if allows(option) { "allow" } else { "deny" }.into(),
            variant: None,
            intent: None,
        };
        let request = Request {
            id: name.clone(),
            provider: ID.into(),
            name: tool.name,
            mcp: tool.mcp,
            kind: RequestKind::Tool,
            title: asked["title"].as_str().map(Into::into),
            description: None,
            input: Some(asked["rawInput"].as_object().cloned().unwrap_or_default()),
            detail: Some(tool.detail),
            suggestions: None,
            actions: Some(list(options).map(action).collect()),
            metadata: None,
        };
        let asked = Asked {
            id,
            about: About::Tool(options.clone()),
            turn: self.turn().unwrap_or_default().into(),
        };
        self.asked.insert(name, asked);
        self.say(What::Asked(Box::new(request)));
        self.schedule(now);
    }

    /// `elicitation/create`: questions for the user. `id` is the agent's own name for the request.
    pub fn ask_form(&mut self, id: Value, params: &Value, now: Instant) {
        if self.turn.as_ref().is_some_and(|turn| turn.stopping) {
            self.happened.answers.push((id, form::canceled()));
            return;
        }
        let is_own = !self.session.is_empty() && params["sessionId"] == *self.session;
        // Outside of a turn nobody would see it.
        let turn = self.turn().filter(|_| is_own).map(str::to_owned);
        let Some((turn, form)) = turn.zip(Form::read(params)) else {
            self.happened.answers.push((id, form::declined()));
            return;
        };
        self.forms += 1;
        let number = self.forms;
        let tool_id = params["toolCallId"].as_str();
        let tool = tool_id.and_then(|id| self.tools.get(id));
        let tool = tool.map(|one| one.tool.shown(&self.servers).name);
        let name = match tool_id {
            Some(tool) => format!("elicitation:{tool}:{number}"),
            None => format!("elicitation:{number}"),
        };
        let questions = Value::from(form.questions.clone());
        let request = Request {
            id: name.clone(),
            provider: ID.into(),
            name: tool.unwrap_or_else(|| "Question".into()),
            mcp: None,
            kind: RequestKind::Question,
            title: Some(form.title.clone()),
            description: form.message.clone(),
            input: Some(Map::from_iter([("questions".into(), questions)])),
            detail: None,
            suggestions: None,
            actions: None,
            metadata: None,
        };
        let about = About::Form(form);
        self.asked.insert(name, Asked { id, about, turn });
        self.say(What::Asked(Box::new(request)));
        self.schedule(now);
    }

    pub fn answer(
        &mut self,
        request: &str,
        answer: &Answer,
        now: Instant,
    ) -> Result<(), ProviderError> {
        let missing =
            || ProviderError(format!("No pending permission request with id '{request}'"));
        let asked = self.asked.get(request).ok_or_else(missing)?;
        let options = match &asked.about {
            About::Tool(options) => options,
            About::Form(form) => {
                let reply = form.reply(answer);
                self.settle_with(request, reply, answer.clone());
                self.schedule(now);
                return Ok(());
            }
        };
        let (action, yes) = match answer {
            Answer::Allow {
                selected_action_id, ..
            } => (selected_action_id, true),
            Answer::Deny {
                selected_action_id, ..
            } => (selected_action_id, false),
        };
        let option = match action {
            Some(action) => {
                let option = chosen(options, answer);
                let behavior = if yes { "allow" } else { "deny" };
                Some(option.ok_or_else(|| {
                    ProviderError(format!(
                        "ACP permission action '{action}' does not exist or does not match \
                         '{behavior}' behavior"
                    ))
                })?)
            }
            None => {
                let option = list(options).find(|option| allows(option) == yes);
                option.and_then(|option| option["optionId"].as_str().map(Into::into))
            }
        };
        self.settle_with(request, selected(option.as_deref()), answer.clone());
        self.schedule(now);
        Ok(())
    }

    /// Nobody can answer the request any more.
    fn take_back(&mut self, request: &str) {
        let reply = match self.asked.get(request).map(|asked| &asked.about) {
            Some(About::Form(_)) => form::canceled(),
            _ => selected(None),
        };
        self.settle_with(request, reply, Answer::too_late("Resolved by provider"));
    }

    fn settle_with(&mut self, request: &str, reply: Value, answer: Answer) {
        let Some(asked) = self.asked.shift_remove(request) else {
            return;
        };
        self.happened.answers.push((asked.id, reply));
        self.happened.events.push(Event {
            turn: asked.turn,
            what: What::Answered {
                request: request.into(),
                answer,
            },
        });
    }

    /// Takes back what the turn asked for, or everything.
    pub fn cancel_requests(&mut self, turn: Option<&str>) {
        let all = self.asked.iter();
        let all = all.filter(|(_, asked)| turn.is_none_or(|turn| asked.turn == turn));
        let all: Vec<_> = all.map(|(request, _)| request.clone()).collect();
        for request in all {
            self.take_back(&request);
        }
    }

    /// A turn that begins with the message in the request with this number.
    pub fn begin(&mut self, turn: &str, number: u64, prompt: &Prompt) {
        if self.turn.is_some() {
            // Only its tools still ran, and they go on.
            self.complete(true);
        }
        self.replay = Replay::Over;
        self.message = None;
        self.turn = Some(Turn {
            id: turn.into(),
            asked: Some(number),
            waiting: VecDeque::new(),
            deferred: false,
            stopping: false,
            reply: Reply::Nothing,
            last: None,
        });
        self.name(prompt);
    }

    /// Antigravity has the message.
    pub fn name(&mut self, prompt: &Prompt) {
        for named in own_names(prompt) {
            self.say(named);
        }
    }

    /// The agent never got the turn's message.
    pub fn abandon(&mut self) {
        self.turn = None;
    }

    /// Whether the turn only waits for its tools, so that a message can be added to it.
    pub fn takes_more(&self, id: &str) -> bool {
        let turn = self.turn.as_ref().filter(|turn| turn.id == id);
        turn.is_some_and(|turn| turn.deferred && !turn.stopping)
    }

    /// Adds a message to the turn.
    pub fn add(&mut self, number: u64, prompt: Value, now: Instant) {
        if let Some(turn) = &mut self.turn {
            turn.waiting.push_back((number, prompt));
            self.message = None;
            self.send_next();
            self.schedule(now);
        }
    }

    /// Tells the user that a message they added to the turn failed.
    fn unheard(&mut self, why: &str) {
        let message = match why {
            "" => "Follow-up prompt failed".to_owned(),
            why => format!("Follow-up prompt failed\n{why}"),
        };
        let row = json!({ "type": "notification", "level": "error", "message": message });
        let row = row.as_object().cloned().unwrap_or_default();
        self.say(What::Item(Item::Other(row)));
    }

    fn send_next(&mut self) {
        let turn = self.turn.as_mut().filter(|turn| turn.asked.is_none());
        let Some(turn) = turn else { return };
        if let Some((number, prompt)) = turn.waiting.pop_front() {
            turn.asked = Some(number);
            turn.last = None;
            if turn.reply == Reply::SettledWithTools {
                turn.reply = Reply::Nothing;
            }
            self.message = None;
            self.happened.next = Some((number, prompt));
        }
    }

    /// The answer to the request with this number.
    pub fn finished(
        &mut self,
        number: u64,
        answer: Result<Value, Refusal>,
        details: Option<String>,
        now: Instant,
    ) {
        let turn = self.turn.as_mut();
        let Some(turn) = turn.filter(|turn| turn.asked == Some(number)) else {
            return;
        };
        turn.asked = None;
        let was_deferred = turn.deferred;
        let has_more = !turn.waiting.is_empty();
        let stopping = turn.stopping;
        let last = turn.last.clone().unwrap_or_default();
        let answer = match answer {
            Ok(answer) => answer,
            Err(error) if was_deferred => {
                // The turn goes on without it, as in Paseo. If the program is gone, the turn ends
                // anyway, and that says why.
                if let Refusal::Refused { message, .. } = &error {
                    self.unheard(message);
                }
                self.send_next();
                self.schedule(now);
                return;
            }
            Err(Refusal::Refused { code, message }) => {
                self.fail(message, Some(code.to_string()), details);
                return;
            }
            Err(error) => {
                self.fail(error.to_string(), None, None);
                return;
            }
        };
        let used = &answer["usage"];
        if used.is_object() {
            self.usage.input_tokens = used["inputTokens"].as_u64();
            self.usage.output_tokens = used["outputTokens"].as_u64();
            self.usage.cached_input_tokens = used["cachedReadTokens"].as_u64();
            self.say(What::Used(self.usage));
        }
        let why = answer["stopReason"].as_str().unwrap_or_default();
        if why == "cancelled" {
            self.cancel();
            return;
        }
        let ended_well = why == "end_turn";
        if let Some(error) = failure(&last).filter(|_| ended_well) {
            if has_more {
                let error = error.to_owned();
                self.unheard(&error);
            } else {
                self.fail(error.into(), None, None);
                return;
            }
        } else if !ended_well && !has_more {
            self.complete(false);
            return;
        }
        if !was_deferred {
            if stopping || !self.waits_for_tools() {
                self.complete(false);
                return;
            }
            self.message = None;
            if let Some(turn) = &mut self.turn {
                turn.deferred = true;
            }
        }
        self.send_next();
        self.schedule(now);
    }

    /// Finds out when the turn is over, if nothing else happens.
    fn schedule(&mut self, now: Instant) {
        self.settle_at = None;
        let waits = self.waits_for_tools();
        let Some(turn) = &self.turn else { return };
        let goes_on = turn.asked.is_some() || !turn.waiting.is_empty() || turn.stopping;
        let needed = waits || !self.asked.is_empty() || !self.compacting.is_empty();
        if turn.deferred && !goes_on && !needed {
            let settled = matches!(turn.reply, Reply::Settled | Reply::SettledWithTools);
            self.settle_at = Some(now + if settled { SETTLED } else { QUIET });
        }
    }

    /// Ends the turn if its time has come.
    pub fn settle(&mut self, now: Instant) {
        if self.settle_at.is_none_or(|at| at > now) {
            return;
        }
        let last = self.turn.as_ref().and_then(|turn| turn.last.as_deref());
        match failure(last.unwrap_or_default()).map(str::to_owned) {
            Some(error) => self.fail(error, None, None),
            None => self.complete(false),
        }
    }

    /// The user stops the turn. `true` if only its tools still run, because the agent does not say
    /// when those have ended.
    pub fn stop(&mut self) -> bool {
        let Some(turn) = &mut self.turn else {
            return false;
        };
        turn.stopping = true;
        self.settle_at = None;
        let (id, deferred) = (turn.id.clone(), turn.deferred);
        if deferred {
            self.forget_tools();
        }
        self.cancel_requests(Some(&id));
        deferred
    }

    /// The turn was stopped, and its program with it.
    pub fn stopped(&mut self, turn: &str) {
        if self.turn() == Some(turn) {
            self.forget_tools();
            self.cancel();
        }
    }

    fn forget_tools(&mut self) {
        let open = self.tools.iter().filter(|(_, one)| one.tool.is_open());
        self.canceled.extend(open.map(|(id, _)| id.clone()));
    }

    /// The program is gone. `why` tells how.
    pub fn lost(&mut self, why: &str) {
        self.cancel_requests(None);
        if self.turn.is_some() {
            self.fail(why.into(), None, None);
        }
        self.leave_subagents();
    }

    fn complete(&mut self, tools_go_on: bool) {
        self.end_tools(ToolStatus::Completed, tools_go_on);
        self.end(Outcome::Completed {
            usage: None,
            metrics: vec![],
        });
    }

    fn cancel(&mut self) {
        self.end_tools(ToolStatus::Canceled, false);
        self.end(Outcome::Canceled {
            reason: "Canceled by provider".into(),
        });
    }

    fn fail(&mut self, error: String, code: Option<String>, details: Option<String>) {
        self.end_tools(ToolStatus::Failed, false);
        self.end(Outcome::Failed {
            error,
            code,
            details,
        });
    }

    fn end(&mut self, outcome: Outcome) {
        self.message = None;
        self.settle_at = None;
        let turn = self.turn().unwrap_or_default().to_owned();
        self.cancel_requests(Some(&turn));
        let status = match outcome {
            Outcome::Completed { .. } => ToolStatus::Completed,
            Outcome::Canceled { .. } => ToolStatus::Canceled,
            Outcome::Failed { .. } => ToolStatus::Failed,
        };
        let now = Instant::now();
        self.with_subagents(|subagents| subagents.turn_ended(status, now));
        self.say(What::Ended(outcome));
        self.turn = None;
    }

    /// No tool outlives its turn, except for those that go on beside the next one.
    fn end_tools(&mut self, status: ToolStatus, awaited_go_on: bool) {
        let mut ended = vec![];
        for one in self.tools.values_mut() {
            let goes_on = awaited_go_on && one.live && one.tool.is_awaited();
            if !one.visible || !one.tool.is_open() || goes_on {
                continue;
            }
            let mut shown = one.tool.shown(&self.servers);
            shown.status = status;
            let failed = status == ToolStatus::Failed;
            shown.error = failed.then(|| json!({ "message": "Turn failed" }));
            ended.push(Item::ToolCall(Box::new(shown)));
            one.tool.end(status == ToolStatus::Completed);
        }
        ended.extend(self.compacting.drain().map(|id| compaction(&id, true)));
        for item in ended {
            self.say(What::Item(item));
        }
    }
}

fn request_id(tool: &str) -> String {
    format!("permission:{tool}")
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn allows(option: &Value) -> bool {
    let kind = option["kind"].as_str().unwrap_or_default();
    kind.starts_with("allow")
}

/// The option that allows a tool once. `None` if two options allow the same, because then they
/// differ in something that only the user can decide.
fn only_this_time(options: &Value) -> Option<&str> {
    let kinds = || {
        let allowed = list(options).filter(|option| allows(option));
        allowed.filter_map(|option| option["kind"].as_str())
    };
    let is_clear = kinds().collect::<HashSet<_>>().len() == kinds().count();
    let mut options = list(options).filter(|_| is_clear);
    options.find(|option| option["kind"] == "allow_once")?["optionId"].as_str()
}

fn selected(option: Option<&str>) -> Value {
    match option {
        Some(option) => json!({ "outcome": { "outcome": "selected", "optionId": option } }),
        None => json!({ "outcome": { "outcome": "cancelled" } }),
    }
}

fn compaction(id: &str, done: bool) -> Item {
    let status = if done { "completed" } else { "loading" };
    let row = [("type", "compaction"), ("id", id), ("status", status)];
    let row = row.map(|(name, value)| (name.to_owned(), value.into()));
    Item::Other(row.into_iter().collect())
}

fn command(command: &Value) -> Command {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let name = text(&command["name"]);
    let is_own = COMMANDS.contains(&&*name);
    Command {
        description: text(&command["description"]),
        argument_hint: text(&command["input"]["hint"]),
        kind: Some(match is_own {
            true => CommandKind::Command,
            false => CommandKind::Skill,
        }),
        name,
    }
}

fn setting(option: &Value) -> Option<Setting> {
    let key = option["id"].as_str()?.to_owned();
    let label = option["name"].as_str().unwrap_or(&key).to_owned();
    let description = option["description"].as_str();
    let description = description.filter(|text| !text.is_empty());
    let description = description.map(Into::into);
    Some(if option["type"] == "boolean" {
        Setting::Toggle {
            key,
            label,
            description,
            tooltip: None,
            icon: None,
        }
    } else {
        let choices = Offer::choices_of(option).into_iter();
        let choices = choices.map(|(value, label)| Choice { value, label });
        Setting::Select {
            key,
            label,
            description,
            tooltip: None,
            icon: None,
            desktop_trigger: None,
            default_value: option["currentValue"].as_str().map(Into::into),
            choices: choices.collect(),
        }
    })
}

/// Adds a row to a conversation, or a piece to its last row.
fn add(items: &mut Vec<Item>, item: Item) {
    let more = item.streamed_text().unwrap_or_default().to_owned();
    match (items.last_mut(), &item) {
        (
            Some(Item::AssistantMessage { text, message_id }),
            Item::AssistantMessage { message_id: id, .. },
        ) if message_id == id => text.push_str(&more),
        (Some(Item::Reasoning { text }), Item::Reasoning { .. }) => text.push_str(&more),
        (
            Some(Item::UserMessage {
                text, message_id, ..
            }),
            Item::UserMessage {
                text: more,
                message_id: id,
                ..
            },
        ) if message_id == id => text.push_str(more),
        (_, Item::ToolCall(call)) => {
            let same = items.iter_mut().find(
                |one| matches!(one, Item::ToolCall(before) if before.call_id == call.call_id),
            );
            match same {
                Some(same) => *same = item,
                None => items.push(item),
            }
        }
        _ => items.push(item),
    }
}

#[cfg(test)]
mod tests;
