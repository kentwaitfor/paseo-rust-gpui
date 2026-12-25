//! What a Codex server says during a conversation, turned into events, and what the user's answers
//! mean to it. Nothing here talks to the server.

use std::collections::{HashMap, HashSet};

use paseo_core::agents::{Answer, Change, Outcome, Prompt, Request, Saved, Usage};
use paseo_core::timeline::{Item, Task, ToolCall, ToolStatus};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::hooks::Admission;
use super::items;
use super::plans::{self, Plan};
use super::questions::{self, QUESTIONS, Questions, Resolution};
use super::requests::{Kind, Pending};
use super::rewind::Messages;
use super::subagents::{Subagents, asked};
use super::texts::{Texts, compaction_for};
use crate::providers::{Event, ProviderError, Row, Unanswered, What};

pub struct Conversation {
    /// Codex's name for the conversation, which it calls a thread.
    thread: String,
    cwd: String,
    /// What to save about the conversation.
    metadata: Map<String, Value>,
    /// Codex writes the conversation down with the first turn.
    is_saved: bool,
    plans_only: bool,
    turn: Option<Turn>,
    /// The turn before, whose last events may still arrive.
    over: Option<Turn>,
    usage: Option<Usage>,
    pending: Vec<Pending>,
    /// The plan that waits for the user, also after its turn.
    plan: Option<Plan>,
    /// What Codex asked without waiting for the answer.
    questions: Questions,
    /// What the turn was given and Codex did not name yet.
    unnamed: Vec<Given>,
    /// The user's messages. Codex says each twice.
    messages: Messages,
    warnings: HashSet<String>,
    subagents: Subagents,
    /// How often the user asked for a shorter conversation and Codex did not begin yet.
    asked_to_compact: usize,
}

struct Given {
    messages: Vec<String>,
    /// `None` for the message that began the turn, which can only be the first one.
    text: Option<String>,
    /// Whether the conversation does not show it yet.
    is_hidden: bool,
}

#[derive(Default)]
struct Turn {
    id: String,
    /// Codex's own name for it, once known.
    native: Option<String>,
    stopping: bool,
    texts: Texts,
    /// What each tool call does, for the question whether it may.
    details: HashMap<String, Value>,
    /// Calls that the user refused, with the reason that the user gave.
    refused: HashMap<String, Value>,
    /// The process of each command that runs, by its call.
    processes: HashMap<String, String>,
    /// Processes that started after the turn was told to stop.
    late: Vec<String>,
    /// The tool calls that ended.
    ended: HashSet<String>,
    /// The items that make the conversation shorter now, and whether the user asked for it.
    compacting: Vec<(String, bool)>,
    /// The latest plan that Codex made in planning mode.
    plan: Option<String>,
    retry: Option<Retry>,
    admission: Admission,
}

/// Codex lost its model for a moment. One line shows the latest try.
struct Retry {
    call: String,
    message: String,
    details: Option<String>,
}

/// What the server gets back at once.
#[derive(Debug, PartialEq)]
pub enum Response {
    /// The user has to answer first.
    Later,
    Now(Value),
    /// This daemon does not know the question.
    Refusal,
}

impl Conversation {
    /// `metadata` is what to save about it. See [`Conversation::saved`].
    pub fn new(
        thread: String,
        cwd: String,
        metadata: Map<String, Value>,
        is_saved: bool,
        plans_only: bool,
    ) -> Self {
        Self {
            subagents: Subagents::new(thread.clone(), cwd.clone()),
            questions: Questions::read(metadata.get(QUESTIONS)),
            thread,
            cwd,
            metadata,
            is_saved,
            plans_only,
            turn: None,
            over: None,
            usage: None,
            pending: vec![],
            plan: None,
            unnamed: vec![],
            messages: Messages::default(),
            warnings: HashSet::new(),
            asked_to_compact: 0,
        }
    }

    /// Codex's name for the conversation.
    pub fn thread(&self) -> &str {
        &self.thread
    }

    /// Where Codex keeps the conversation.
    pub fn saved(&self) -> Saved {
        Saved {
            id: self.thread.clone(),
            native_handle: Some(self.thread.as_str().into()),
            metadata: self.metadata.clone(),
        }
    }

    /// The user's messages that Codex has.
    pub fn messages(&self) -> &Messages {
        &self.messages
    }

    /// Knows what was in the conversation before it was opened.
    pub fn remember(&mut self, messages: Messages, helpers: Subagents) {
        self.messages = messages;
        self.subagents.remember(helpers);
    }

    /// Goes on in a copy of the conversation that Codex made. `metadata` is about the copy.
    pub fn go_on_in(&mut self, thread: String, metadata: Map<String, Value>) {
        self.subagents = Subagents::new(thread.clone(), self.cwd.clone());
        self.thread = thread;
        self.metadata = metadata;
        self.is_saved = true;
        self.over = None;
    }

    /// Takes over a change that counts from the next turn.
    pub fn change(&mut self, change: &Change, plans_only: bool) {
        change.note(&mut self.metadata);
        self.plans_only = plans_only;
    }

    pub fn has_turn(&self) -> bool {
        self.turn.is_some()
    }

    /// The events of a new turn belong to `turn` from now on.
    pub fn begin(&mut self, turn: &str, prompt: &Prompt) {
        self.turn = Some(Turn {
            id: turn.into(),
            ..Turn::default()
        });
        // Without an id nobody sent it from here, and the conversation has to show it.
        let sent = (!prompt.ids.is_empty()).then(|| Given {
            messages: prompt.ids.clone(),
            text: None,
            is_hidden: false,
        });
        self.unnamed = sent.into_iter().collect();
    }

    /// The user asks Codex to make the conversation shorter, or Codex refused that.
    pub fn compacts(&mut self, asked: bool) {
        self.asked_to_compact = match asked {
            true => self.asked_to_compact + 1,
            false => self.asked_to_compact.saturating_sub(1),
        };
    }

    /// Codex is about to get another message for the turn.
    /// `is_hidden` says that the conversation does not show it yet.
    pub fn add(&mut self, prompt: &Prompt, text: String, is_hidden: bool) {
        self.unnamed.push(Given {
            messages: prompt.ids.clone(),
            text: Some(text),
            is_hidden,
        });
    }

    /// Codex did not take it.
    pub fn not_added(&mut self, prompt: &Prompt) {
        self.unnamed.retain(|given| given.messages != prompt.ids);
    }

    /// The turn did not start after all.
    pub fn abandon(&mut self, turn: &str) {
        self.turn.take_if(|current| current.id == turn);
    }

    pub fn native_turn(&self, turn: &str) -> Option<String> {
        let current = self.turn.as_ref().filter(|current| current.id == turn)?;
        current.native.clone()
    }

    /// Codex answered the start of `turn` with its own name for it.
    pub fn identify(&mut self, turn: &str, native: &str) {
        if let Some(current) = &mut self.turn
            && current.id == turn
            && current.native.is_none()
        {
            current.native = Some(native.into());
        }
    }

    /// Notes whether the turn has to stop. If Codex refuses that, it goes on as before.
    pub fn stopping(&mut self, turn: &str, stopping: bool) {
        if let Some(current) = &mut self.turn
            && current.id == turn
        {
            current.stopping = stopping;
        }
    }

    pub fn is_stopping(&self, turn: &str) -> bool {
        let current = self.turn.as_ref().filter(|current| current.id == turn);
        current.is_some_and(|current| current.stopping)
    }

    /// The commands that started after their turn was told to stop, since the last call.
    pub fn late_processes(&mut self) -> Vec<String> {
        let turns = self.turn.iter_mut().chain(&mut self.over);
        turns.flat_map(|turn| turn.late.drain(..)).collect()
    }

    /// The commands that the turn runs now. Codex leaves them running when the turn stops.
    pub fn processes(&self, turn: &str) -> Vec<String> {
        let current = self.turn.iter().filter(|current| current.id == turn);
        let processes = current.flat_map(|current| current.processes.values().cloned());
        processes.collect()
    }

    pub fn notice(&mut self, method: &str, params: &Value) -> Vec<Event> {
        if method == "serverRequest/resolved" {
            return self.withdrawn(&params["requestId"]);
        }
        let thread = params["threadId"].as_str();
        let thread = thread.or(params["thread"]["id"].as_str());
        if let Some(thread) = thread.filter(|thread| *thread != self.thread) {
            let news = self.subagents.notice(thread, method, params);
            return events(self.current(), news);
        }
        let is_item = ["item/started", "item/completed"].contains(&method);
        if is_item && let Some(turn) = &mut self.turn {
            let native = params["turnId"].as_str();
            if native.is_none() || turn.is(native) {
                turn.admission.saw(&params["item"]);
            }
        }
        if is_item && let Some(news) = self.subagents.item(&params["item"]) {
            return events(self.current(), news);
        }
        if method == "thread/tokenUsage/updated" {
            // This also arrives when an old conversation is opened again.
            let usage = usage(&params["tokenUsage"]);
            self.usage = Some(usage);
            let turn = self.turn.as_ref().map(|turn| turn.id.clone());
            return vec![Event {
                turn: turn.unwrap_or_default(),
                what: What::Used(usage),
            }];
        }
        if method == "turn/started" {
            return self.turn_started(&params["turn"]);
        }
        let native = params["turnId"].as_str().or(params["turn"]["id"].as_str());
        if native.is_some()
            && let Some(over) = self.over.as_mut().filter(|over| over.is(native))
        {
            if method == "item/started" {
                over.note_late(&params["item"]);
            }
            // A command that was stopped with its turn ends a moment after it.
            let ended = method == "item/completed" && over.runs(&params["item"]);
            let last = ended.then(|| over.item(&params["item"], false, &self.cwd));
            return events(&over.id, last.flatten().map(What::Item));
        }
        let item = &params["item"];
        let Some(turn) = &mut self.turn else {
            return vec![];
        };
        if native.is_some() && native != turn.native.as_deref() {
            return vec![];
        }
        if item["type"] == "userMessage" {
            let id = turn.id.clone();
            return events(&id, self.message(item, native));
        }
        if self.plans_only {
            let plan = match method {
                "turn/plan/updated" => plans::from_steps(&params["plan"]),
                "item/completed" if item["type"] == "plan" => {
                    plans::tidy(item["text"].as_str().unwrap_or_default())
                }
                _ => String::new(),
            };
            if !plan.is_empty() {
                // The user is asked about it after the turn.
                turn.plan = Some(plan);
                return vec![];
            }
        }
        let mut out = vec![];
        match method {
            "item/agentMessage/delta" | "item/reasoning/summaryTextDelta" => {
                turn.resumed(&mut out);
                out.extend(turn.texts.piece(method, params).map(What::Item));
            }
            "item/started" | "item/completed" => {
                let started = method == "item/started";
                if started {
                    turn.resumed(&mut out);
                    turn.note_late(item);
                } else if let Some(request) = self.questions.receive(item) {
                    self.metadata
                        .insert(QUESTIONS.into(), self.questions.saved());
                    let saved = Saved {
                        id: self.thread.clone(),
                        native_handle: Some(self.thread.as_str().into()),
                        metadata: self.metadata.clone(),
                    };
                    out.extend([What::Remembered(saved), What::Asked(Box::new(request))]);
                }
                let shown = match item["type"] == "contextCompaction" {
                    true => turn.compaction(item, started, &mut self.asked_to_compact),
                    false => turn.item(item, started, &self.cwd),
                };
                out.extend(shown.map(What::Item));
            }
            "turn/plan/updated" if !self.plans_only => {
                let items = params["plan"].as_array().into_iter().flatten();
                let items = items.enumerate().map(task).collect();
                out.push(What::Item(Item::Todo { items }));
            }
            "error" if params["willRetry"] == true => {
                let retry = Retry {
                    call: match turn.retry.take() {
                        Some(before) => before.call,
                        None => format!("codex-retry:{}", Uuid::new_v4()),
                    },
                    message: text(&params["error"]["message"]).unwrap_or_default(),
                    details: text(&params["error"]["additionalDetails"]),
                };
                out.push(retry.line(ToolStatus::Running, None));
                turn.retry = Some(retry);
            }
            "warning" => {
                let message = text(&params["message"]).unwrap_or_default();
                if self.warnings.insert(message.clone()) {
                    out.push(What::Item(notification("warning", message)));
                }
            }
            "hook/completed" if native.is_some() => {
                let refusal = turn.admission.hook(&params["run"]);
                let shown = refusal.map(|why| What::Item(notification("error", why)));
                out.extend(shown);
            }
            "turn/completed" => return self.turn_ended(&params["turn"]),
            _ => tracing::trace!(method, "Codex said more than a conversation shows"),
        }
        let turn = turn.id.clone();
        events(&turn, out)
    }

    /// The user's message, as Codex has it. One that the user did not send from here is news.
    fn message(&mut self, item: &Value, turn: Option<&str>) -> Vec<What> {
        let Item::UserMessage {
            text,
            message_id: Some(name),
            client_message_id: sent_as,
            images,
        } = asked(item)
        else {
            return vec![];
        };
        if !self.messages.add(&name, turn) {
            return vec![];
        }
        let find = |fits: &dyn Fn(&Given) -> bool| self.unnamed.iter().position(fits);
        let place = match &sent_as {
            Some(id) => find(&|given| given.messages.contains(id)),
            None => {
                let has = |given: &Given, fits: &dyn Fn(&str) -> bool| {
                    given.text.as_deref().is_none_or(fits)
                };
                let exactly = find(&|given| has(given, &|given| given == text));
                exactly.or_else(|| find(&|given| has(given, &|given| given.trim() == text.trim())))
            }
        };
        let Some(place) = place else {
            return vec![What::Item(Item::UserMessage {
                text,
                message_id: Some(name),
                client_message_id: sent_as,
                images,
            })];
        };
        let given = self.unnamed.remove(place);
        let first = given.messages.first().filter(|_| given.is_hidden);
        let shown = first.map(|id| {
            What::Item(Item::UserMessage {
                text: text.clone(),
                message_id: Some(id.clone()),
                client_message_id: Some(id.clone()),
                images,
            })
        });
        let named = What::Named {
            messages: given.messages.clone(),
            name,
            text,
        };
        shown.into_iter().chain([named]).collect()
    }

    /// The turn that runs, or an empty name.
    fn current(&self) -> &str {
        self.turn.as_ref().map_or("", |turn| &turn.id)
    }

    fn turn_started(&mut self, started: &Value) -> Vec<Event> {
        let native = started["id"].as_str();
        if native.is_none() || self.over.as_ref().is_some_and(|over| over.is(native)) {
            return vec![];
        }
        // Codex can go on by itself, for example towards a goal.
        let began = self.turn.is_none().then_some(What::Began);
        let turn = self.turn.get_or_insert_with(|| Turn {
            id: Uuid::new_v4().to_string(),
            ..Turn::default()
        });
        if turn.native.is_some() && !turn.is(native) {
            return vec![];
        }
        turn.native = native.map(str::to_owned);
        self.subagents.turn_began();
        let id = turn.id.clone();
        let is_new = !std::mem::replace(&mut self.is_saved, true);
        let saved = is_new.then(|| What::Saved(self.saved()));
        events(&id, began.into_iter().chain(saved))
    }

    fn turn_ended(&mut self, ended: &Value) -> Vec<Event> {
        // Some versions of Codex end the turn without ending this.
        let turn = self.turn.iter_mut();
        let compacting: Vec<_> = turn.flat_map(|turn| turn.compacting.drain(..)).collect();
        let compacted = compacting
            .into_iter()
            .map(|(_, by_user)| compaction_for(false, by_user));
        let mut out = events(self.current(), compacted.map(What::Item));
        let failed = ended["status"] == "failed";
        let outcome = if failed {
            // The daemon withdraws all questions of a failed turn.
            self.pending.clear();
            let error = &ended["error"];
            let kind = &error["codexErrorInfo"];
            let only = |kinds: &serde_json::Map<String, Value>| match kinds.keys().next() {
                Some(kind) if kinds.len() == 1 => Some(kind.clone()),
                _ => None,
            };
            Outcome::Failed {
                error: text(&error["message"]).unwrap_or_else(|| "Codex turn failed".into()),
                code: text(kind).or_else(|| only(kind.as_object()?)),
                details: None,
            }
        } else if ended["status"] == "interrupted" {
            Outcome::Canceled {
                reason: "interrupted".into(),
            }
        } else if let Some(why) = self.turn.as_ref().and_then(|turn| turn.admission.refusal()) {
            self.pending.clear();
            Outcome::Failed {
                error: why.into(),
                code: None,
                details: None,
            }
        } else {
            Outcome::Completed {
                usage: self.usage,
                metrics: vec![],
            }
        };
        out.extend(self.end(outcome));
        out
    }

    /// The server is gone. A plan goes on waiting, unless a turn fails with it.
    pub fn lost(&mut self, why: &str) -> Vec<Event> {
        let turn = self.current().to_owned();
        let has_turn = self.has_turn();
        let plan = self.plan.take_if(|_| has_turn);
        let plan = plan.map(|plan| plan.given_up(&turn));
        let ended = self.end(Outcome::Failed {
            error: why.into(),
            code: None,
            details: None,
        });
        plan.into_iter().flatten().chain(ended).collect()
    }

    /// Goes on with a plan that an earlier server made.
    pub fn keep_plan(&mut self, waiting: Vec<Unanswered>) {
        self.plan = waiting.into_iter().find_map(Plan::of);
    }

    /// Takes the plan that waits back, because of something else that the user did.
    pub fn dismiss_plan(&mut self, why: &str) -> Vec<Event> {
        let plan = self.plan.take();
        let dismissed = plan.map(|plan| plan.answered(Answer::too_late(why), self.current()));
        dismissed.into_iter().flatten().collect()
    }

    /// The plan with this id, if it waits. It does not any more.
    pub fn take_plan(&mut self, request: &str) -> Option<Plan> {
        self.plan.take_if(|plan| plan.id() == request)
    }

    fn end(&mut self, outcome: Outcome) -> Vec<Event> {
        let Some(mut turn) = self.turn.take() else {
            return vec![];
        };
        let mut out = vec![];
        // A helper can work on after the turn, and then its questions stay.
        let ends_all = !matches!(outcome, Outcome::Completed { .. });
        let own = |pending: &mut Pending| ends_all || !pending.is_from_other(&self.thread);
        for pending in self.pending.extract_if(.., own) {
            out.push(pending.answered(Answer::too_late("Interrupted")));
        }
        self.subagents.turn_ended();
        if let Some(retry) = turn.retry.take() {
            out.push(match &outcome {
                Outcome::Completed { .. } => retry.line(ToolStatus::Completed, None),
                Outcome::Failed { error, .. } => {
                    retry.line(ToolStatus::Failed, Some(error.as_str().into()))
                }
                Outcome::Canceled { .. } => retry.line(ToolStatus::Canceled, None),
            });
        }
        let mut out = events(&turn.id, out);
        if let Outcome::Canceled { .. } = outcome {
            for request in self.questions.waiting() {
                let answer = Answer::too_late("Interrupted");
                out.extend(self.settle_question(&request.id, Resolution::NO, answer, &turn.id));
            }
        }
        let is_done = matches!(outcome, Outcome::Completed { .. });
        if let Some(text) = turn.plan.take().filter(|_| is_done && self.plans_only) {
            if let Some(earlier) = self.plan.take() {
                let why = Answer::too_late("Superseded by a newer plan");
                out.extend(earlier.answered(why, &turn.id));
            }
            let plan = Plan::new(&turn.id, text);
            out.extend(events(&turn.id, plan.asked()));
            self.plan = Some(plan);
        }
        out.extend(events(&turn.id, [What::Ended(outcome)]));
        self.over = Some(turn);
        out
    }

    /// The server waits for an answer.
    pub fn request(&mut self, id: Value, method: &str, params: &Value) -> (Vec<Event>, Response) {
        let of_helper = params["threadId"]
            .as_str()
            .is_some_and(|id| id != self.thread);
        if self.turn.is_none() && !of_helper {
            return (vec![], Response::Refusal);
        }
        let turn_id = self.current().to_owned();
        let detail = params["itemId"].as_str().and_then(|item| {
            let own = self.turn.as_ref().and_then(|turn| turn.details.get(item));
            own.or_else(|| self.subagents.detail(item))
        });
        let pending = match method {
            "item/commandExecution/requestApproval" => Pending::command(id, params, &self.cwd),
            "item/fileChange/requestApproval" => Pending::files(id, params, detail),
            "item/tool/requestUserInput" | "tool/requestUserInput" => Pending::question(id, params),
            "mcpServer/elicitation/request" => match Pending::server(id, params) {
                Some(pending) => Some(pending),
                None => {
                    let declined = json!({ "action": "decline", "content": null, "_meta": null });
                    return (vec![], Response::Now(declined));
                }
            },
            _ => None,
        };
        let Some(pending) = pending else {
            tracing::warn!(
                method,
                "Codex asked something that this daemon does not know"
            );
            return (vec![], Response::Refusal);
        };
        let line = pending.line(ToolStatus::Running, None, None);
        let line = line.map(|call| What::Item(call.into()));
        let asked = What::Asked(Box::new(pending.request.clone()));
        self.pending.push(pending);
        let events = events(&turn_id, line.into_iter().chain([asked]));
        (events, Response::Later)
    }

    /// Codex takes back a question.
    fn withdrawn(&mut self, id: &Value) -> Vec<Event> {
        if self.turn.as_ref().is_some_and(|turn| turn.stopping) {
            // The end of the turn clears them all.
            return vec![];
        }
        let known = self.pending.iter().position(|pending| pending.id == *id);
        let gone = known.map(|at| self.pending.remove(at));
        let answered = gone.map(|gone| gone.answered(Answer::too_late("Interrupted")));
        events(self.current(), answered)
    }

    /// The requests that wait, the oldest first.
    pub fn waiting(&self) -> Vec<String> {
        let ids = self
            .pending
            .iter()
            .map(|pending| pending.request.id.clone());
        let plan = self.plan.iter().map(|plan| plan.id().to_owned());
        ids.chain(plan).collect()
    }

    /// Like [`Self::waiting`], with what a message does not settle.
    pub fn is_waiting(&self) -> bool {
        !self.waiting().is_empty() || !self.questions.waiting().is_empty()
    }

    /// The questions and the plan that wait for the user, also without a turn.
    pub fn open_requests(&self) -> Vec<Request> {
        let plan = self.plan.iter().map(|plan| plan.request().clone());
        plan.chain(self.questions.waiting()).collect()
    }

    /// What the answer means for questions that Codex did not wait for. The text is for Codex.
    /// `None` if the request is about something else.
    pub fn resolve_question(
        &self,
        request: &str,
        answer: &Answer,
    ) -> Option<Result<(Resolution, Option<String>), ProviderError>> {
        self.questions.resolve(request, answer)
    }

    /// `turn` is the one that runs now.
    pub fn settle_question(
        &mut self,
        request: &str,
        resolution: Resolution,
        answer: Answer,
        turn: &str,
    ) -> Vec<Event> {
        let Some(row) = self.questions.settle(request, resolution) else {
            return vec![];
        };
        let request = request.into();
        self.metadata
            .insert(QUESTIONS.into(), self.questions.saved());
        let remembered = What::Remembered(self.saved());
        let whats = [
            What::Item(row),
            remembered,
            What::Answered { request, answer },
        ];
        events(turn, whats)
    }

    /// Forgets the questions that are not in the conversation any more.
    pub fn retain_questions(&mut self, rows: &[Row]) -> Vec<Event> {
        let asked = rows.iter().filter_map(|row| questions::asked_in(&row.item));
        let gone = self.questions.retain(&asked.collect());
        self.metadata
            .insert(QUESTIONS.into(), self.questions.saved());
        let gone = gone.into_iter().map(|request| What::Answered {
            request,
            answer: Answer::too_late("Removed by rewind"),
        });
        events(self.current(), gone)
    }

    /// The turn that runs, with Codex's own name for it once that is known.
    pub fn running(&self) -> Option<(String, Option<String>)> {
        let turn = self.turn.as_ref()?;
        Some((turn.id.clone(), turn.native.clone()))
    }

    /// The events for the user's answer, and what the server gets for it.
    pub fn answer(&mut self, request: &str, answer: &Answer) -> Option<(Vec<Event>, Value, Value)> {
        let mut waiting = self.pending.iter();
        let at = waiting.position(|pending| pending.request.id == request)?;
        let pending = self.pending.remove(at);
        let (reply, line) = pending.reply(answer);
        if let (Kind::Command | Kind::Files, Some(call)) = (&pending.kind, &line)
            && let Some(turn) = &mut self.turn
        {
            let reason = call.error.clone().unwrap_or_default();
            turn.refused.insert(call.call_id.clone(), reason);
        }
        let line = line.map(|call| What::Item(call.into()));
        let id = pending.id.clone();
        let answered = pending.answered(answer.clone());
        let events = events(self.current(), line.into_iter().chain([answered]));
        Some((events, id, reply))
    }
}

/// A line of the daemon in the conversation.
fn notification(level: &str, message: String) -> Item {
    let fields = [
        ("type", "notification".into()),
        ("level", level.into()),
        ("message", message.into()),
    ];
    let fields = fields.map(|(name, value): (&str, Value)| (name.to_owned(), value));
    Item::Other(Map::from_iter(fields))
}

impl Turn {
    /// The model answers again after a lost connection.
    fn resumed(&mut self, out: &mut Vec<What>) {
        let retry = self.retry.take();
        out.extend(retry.map(|retry| retry.line(ToolStatus::Completed, None)));
    }

    fn is(&self, native: Option<&str>) -> bool {
        self.native.as_deref() == native
    }

    /// Remembers a command that starts although the turn was told to stop.
    fn note_late(&mut self, item: &Value) {
        if self.stopping && item["type"] == "commandExecution" {
            self.late.extend(text(&item["processId"]));
        }
    }

    /// Whether the tool call started and did not end.
    fn runs(&self, item: &Value) -> bool {
        let id = item["id"].as_str();
        id.is_some_and(|id| self.details.contains_key(id) && !self.ended.contains(id))
    }

    fn item(&mut self, item: &Value, started: bool, cwd: &str) -> Option<Item> {
        let id = item["id"].as_str()?;
        if !started && let Some(rest) = self.texts.finished(item) {
            return rest;
        }
        self.tool(id, item, started, cwd)
    }

    /// The first one that begins after the user asked is the user's.
    fn compaction(&mut self, item: &Value, started: bool, asked: &mut usize) -> Option<Item> {
        let id = item["id"].as_str()?;
        let known = self.compacting.iter().position(|(known, _)| known == id);
        let by_user = match known {
            Some(at) if started => self.compacting[at].1,
            Some(at) => self.compacting.remove(at).1,
            None => {
                let by_user = *asked > 0;
                *asked = asked.saturating_sub(1);
                if started {
                    self.compacting.push((id.into(), by_user));
                }
                by_user
            }
        };
        Some(compaction_for(started, by_user))
    }

    fn tool(&mut self, id: &str, item: &Value, started: bool, cwd: &str) -> Option<Item> {
        let mut call = items::tool_call(item, cwd)?;
        if started {
            self.details.insert(id.into(), call.detail.clone());
        } else {
            self.ended.insert(id.into());
        }
        match text(&item["processId"]) {
            Some(process) if started => drop(self.processes.insert(id.into(), process)),
            _ if !started => drop(self.processes.remove(id)),
            _ => {}
        }
        let refused = self.refused.get(id);
        if let Some(reason) = refused.filter(|_| call.status == ToolStatus::Failed) {
            call.error = Some(reason.clone());
        }
        Some(call.into())
    }
}

impl Retry {
    fn line(&self, status: ToolStatus, error: Option<Value>) -> What {
        let label = match status {
            ToolStatus::Completed => "Reconnected",
            _ => &self.message,
        };
        let mut detail = json!({ "type": "plain_text", "label": label, "icon": "sparkles" });
        if let Some(details) = &self.details {
            detail["text"] = details.as_str().into();
        }
        let metadata = json!({ "synthetic": true, "source": "codex_stream_retry" });
        What::Item(Item::from(ToolCall {
            call_id: self.call.clone(),
            agent_message: None,
            name: "codex_retry".into(),
            mcp: None,
            status,
            error,
            detail,
            metadata: metadata.as_object().cloned(),
        }))
    }
}

fn task((at, step): (usize, &Value)) -> Task {
    let status = match step["status"].as_str() {
        Some("completed") => "completed",
        Some("inProgress" | "in_progress") => "in_progress",
        _ => "pending",
    };
    Task {
        id: Some(at.to_string()),
        text: text(&step["step"]).unwrap_or_default(),
        status: Some(status.into()),
        completed: status == "completed",
        active_form: None,
    }
}

fn usage(tokens: &Value) -> Usage {
    let last = &tokens["last"];
    Usage {
        input_tokens: last["inputTokens"].as_u64(),
        cached_input_tokens: last["cachedInputTokens"].as_u64(),
        output_tokens: last["outputTokens"].as_u64(),
        total_cost_usd: None,
        context_window_max_tokens: tokens["modelContextWindow"].as_u64(),
        context_window_used_tokens: last["totalTokens"].as_u64(),
    }
}

pub fn text(value: &Value) -> Option<String> {
    let text = value.as_str().filter(|text| !text.is_empty());
    text.map(str::to_owned)
}

fn events(turn: &str, what: impl IntoIterator<Item = What>) -> Vec<Event> {
    let turn = || turn.to_owned();
    let events = what.into_iter().map(|what| Event { turn: turn(), what });
    events.collect()
}

#[cfg(test)]
mod tests {
    use paseo_core::agents::RequestKind;

    use super::*;

    fn conversation() -> Conversation {
        let mut conversation =
            Conversation::new("thread".into(), "/work".into(), Map::new(), false, false);
        conversation.begin("t1", &"Hi".into());
        let started = json!({ "threadId": "thread", "turn": { "id": "n1" } });
        let first = whats(conversation.notice("turn/started", &started));
        assert!(matches!(&first[..], [What::Saved(saved)] if saved.id == "thread"));
        conversation
    }

    fn whats(events: Vec<Event>) -> Vec<What> {
        events.into_iter().map(|event| event.what).collect()
    }

    /// Adds the names of the conversation and the turn.
    fn say(conversation: &mut Conversation, method: &str, mut params: Value) -> Vec<What> {
        params["threadId"] = "thread".into();
        params["turnId"] = "n1".into();
        whats(conversation.notice(method, &params))
    }

    fn finish(conversation: &mut Conversation, turn: Value) -> Vec<What> {
        let params = json!({ "threadId": "thread", "turn": turn });
        whats(conversation.notice("turn/completed", &params))
    }

    fn message(text: &str) -> What {
        What::Item(Item::AssistantMessage {
            text: text.into(),
            message_id: Some("m".into()),
        })
    }

    fn run() -> Value {
        json!({ "item": {
            "type": "commandExecution", "id": "c", "command": "/bin/zsh -lc ls", "cwd": "/work",
            "status": "inProgress", "processId": "77",
        } })
    }

    #[test]
    fn a_message_gets_the_name_and_the_words_that_codex_has_for_it() {
        let prompt = |id: &str| Prompt {
            ids: vec![id.into()],
            ..Prompt::from("Look")
        };
        let mut codex = conversation();
        codex.begin("t1", &prompt("one"));
        codex.identify("t1", "n1");
        codex.add(&prompt("two"), "Look\n".into(), false);
        codex.add(&prompt("three"), "Look there".into(), false);
        codex.add(&prompt("four"), "Never mind".into(), false);
        codex.not_added(&prompt("four"));
        let mut said = |id: &str, text: &str, sent_as: Option<&str>| {
            let content = json!([{ "type": "text", "text": text }]);
            let item = json!({
                "type": "userMessage", "id": id, "content": content, "clientId": sent_as,
            });
            let first = say(&mut codex, "item/started", json!({ "item": item }));
            let again = say(&mut codex, "item/completed", json!({ "item": item }));
            assert_eq!(again, vec![]);
            first
        };
        let named = |message: &str, name: &str, text: &str| {
            vec![What::Named {
                messages: vec![message.into()],
                name: name.into(),
                text: text.into(),
            }]
        };
        // The first one always belongs to the message that began the turn.
        assert_eq!(said("a", "Look!", None), named("one", "a", "Look!"));
        let third = said("b", "Look there", Some("three"));
        assert_eq!(third, named("three", "b", "Look there"));
        assert_eq!(said("c", "Look", None), named("two", "c", "Look"));
        let news = said("d", "Never mind", None);
        let [What::Item(Item::UserMessage { message_id, .. })] = &news[..] else {
            panic!("{news:?}");
        };
        assert_eq!(message_id.as_deref(), Some("d"));
    }

    #[test]
    fn a_turn_that_codex_starts_by_itself_is_told_from_start_to_end() {
        let mut codex = conversation();
        let first = json!({ "id": "n1", "status": "completed" });
        finish(&mut codex, first.clone());
        let started = |id: &str| json!({ "threadId": "thread", "turn": { "id": id } });
        // Heard again after its end, the first turn does not come back.
        assert_eq!(codex.notice("turn/started", &started("n1")), vec![]);

        let began = codex.notice("turn/started", &started("n2"));
        let [Event { turn, what }] = &began[..] else {
            panic!("{began:?}");
        };
        assert_eq!(*what, What::Began);
        assert_eq!(codex.native_turn(turn).as_deref(), Some("n2"));
        let ended = json!({ "threadId": "thread", "turn": { "id": "n2", "status": "completed" } });
        let ended = codex.notice("turn/completed", &ended);
        assert!(
            matches!(&ended[..], [Event { turn: same, what: What::Ended(_) }] if same == turn),
            "{ended:?}"
        );
    }

    fn ask(conversation: &mut Conversation) -> String {
        let params = json!({
            "threadId": "thread", "turnId": "n1", "itemId": "c", "reason": "May I?",
            "command": "/bin/zsh -lc ls", "cwd": "/work",
        });
        let method = "item/commandExecution/requestApproval";
        let (events, response) = conversation.request(json!(0), method, &params);
        assert_eq!(response, Response::Later);
        match &whats(events)[..] {
            [What::Asked(request)] => {
                assert_eq!(
                    request.title.as_deref(),
                    Some("Run command: /bin/zsh -lc ls")
                );
                assert_eq!(request.kind, RequestKind::Tool);
                request.id.clone()
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_message_is_never_repeated_or_lost_when_it_is_finished() {
        let mut codex = conversation();
        let delta = |text: &str| json!({ "itemId": "m", "delta": text });
        let done =
            |text: &str| json!({ "item": { "type": "agentMessage", "id": "m", "text": text } });
        let method = "item/agentMessage/delta";
        assert_eq!(say(&mut codex, method, delta(" ")), []);
        assert_eq!(say(&mut codex, method, delta("a")), [message(" a")]);
        assert_eq!(
            say(&mut codex, "item/completed", done(" ab")),
            [message("b")]
        );
        assert_eq!(say(&mut codex, method, delta("x")), [message("x")]);
        assert_eq!(say(&mut codex, "item/completed", done("x")), []);
        assert_eq!(
            say(&mut codex, "item/completed", done("whole")),
            [message("whole")]
        );
    }

    #[test]
    fn events_of_another_turn_or_thread_are_left_out() {
        let mut codex = conversation();
        let mut params = json!({ "itemId": "m", "delta": "a", "threadId": "thread" });
        params["turnId"] = "n0".into();
        assert_eq!(codex.notice("item/agentMessage/delta", &params), []);
        params["turnId"] = "n1".into();
        params["threadId"] = "child".into();
        assert_eq!(codex.notice("item/agentMessage/delta", &params), []);

        finish(&mut codex, json!({ "id": "n1", "status": "interrupted" }));
        codex.begin("t2", &"Again".into());
        let late = json!({ "threadId": "thread", "turn": { "id": "n1" } });
        codex.notice("turn/started", &late);
        assert_eq!(codex.native_turn("t2"), None);
        assert_eq!(
            finish(&mut codex, json!({ "id": "n1", "status": "completed" })),
            []
        );
        codex.identify("t2", "n2");
        assert_eq!(codex.native_turn("t2").as_deref(), Some("n2"));
    }

    #[test]
    fn a_stopped_command_ends_after_its_turn() {
        let mut codex = conversation();
        say(&mut codex, "item/started", run());
        finish(&mut codex, json!({ "id": "n1", "status": "interrupted" }));
        codex.begin("t2", &"Again".into());
        let mut item = run()["item"].take();
        item["status"] = "failed".into();
        let late = json!({ "threadId": "thread", "turnId": "n1", "item": item });
        let events = codex.notice("item/completed", &late);
        let [Event { turn, what }] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(turn, "t1");
        assert!(
            matches!(what, What::Item(Item::ToolCall(call)) if call.status == ToolStatus::Failed)
        );
        assert_eq!(codex.notice("item/completed", &late), []);
    }

    #[test]
    fn a_refused_command_keeps_the_users_reason() {
        let mut codex = conversation();
        say(&mut codex, "item/started", run());
        let request = ask(&mut codex);
        let answer = Answer::too_late("not today");
        let (events, id, reply) = codex.answer(&request, &answer).unwrap();
        assert_eq!((id, reply), (json!(0), json!({ "decision": "decline" })));
        let events = whats(events);
        let [What::Item(Item::ToolCall(call)), What::Answered { .. }] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(call.error, Some(json!({ "message": "not today" })));
        assert_eq!(call.metadata.as_ref().unwrap()["denied"], true);

        let mut declined = run();
        declined["item"]["status"] = "declined".into();
        let later = say(&mut codex, "item/completed", declined);
        let [What::Item(Item::ToolCall(call))] = &later[..] else {
            panic!("{later:?}");
        };
        assert_eq!(call.error, Some(json!({ "message": "not today" })));
        assert!(codex.answer(&request, &answer).is_none());
    }

    #[test]
    fn stopping_names_the_processes_and_clears_the_questions() {
        let mut codex = conversation();
        say(&mut codex, "item/started", run());
        ask(&mut codex);
        codex.stopping("t1", true);
        assert!(codex.is_stopping("t1"));
        assert_eq!(codex.processes("t1"), ["77"]);
        assert_eq!(
            say(
                &mut codex,
                "serverRequest/resolved",
                json!({ "requestId": 0 })
            ),
            []
        );
        let ended = finish(&mut codex, json!({ "id": "n1", "status": "interrupted" }));
        assert!(matches!(
            &ended[..],
            [What::Answered { .. }, What::Ended(Outcome::Canceled { .. })]
        ));
        assert!(codex.waiting().is_empty());
    }

    #[test]
    fn a_command_that_starts_after_the_stop_is_named_once() {
        let mut codex = conversation();
        codex.stopping("t1", true);
        assert!(codex.late_processes().is_empty());
        say(&mut codex, "item/started", run());
        assert_eq!(codex.late_processes(), ["77"]);
        assert!(codex.late_processes().is_empty());
        finish(&mut codex, json!({ "id": "n1", "status": "interrupted" }));
        say(&mut codex, "item/started", run());
        assert_eq!(codex.late_processes(), ["77"]);
    }

    #[test]
    fn a_failed_turn_says_why() {
        let mut codex = conversation();
        let retry = json!({ "willRetry": true, "error": { "message": "Reconnecting 1/5" } });
        assert_eq!(say(&mut codex, "error", retry).len(), 1);
        let error = json!({ "message": "no", "codexErrorInfo": { "usageLimit": {} } });
        let turn = json!({ "id": "n1", "status": "failed", "error": error });
        let ended = finish(&mut codex, turn);
        let [
            What::Item(Item::ToolCall(retry)),
            What::Ended(Outcome::Failed { error, code, .. }),
        ] = &ended[..]
        else {
            panic!("{ended:?}");
        };
        assert_eq!(retry.status, ToolStatus::Failed);
        assert_eq!((&**error, code.as_deref()), ("no", Some("usageLimit")));
    }

    #[test]
    fn unknown_questions_are_refused_instead_of_left_open() {
        let mut codex = conversation();
        let (events, response) = codex.request(json!(1), "item/new/thing", &json!({}));
        assert_eq!((events, response), (vec![], Response::Refusal));
        let link = json!({ "threadId": "thread", "serverName": "s", "mode": "url", "message": "" });
        let (_, response) = codex.request(json!(2), "mcpServer/elicitation/request", &link);
        assert!(matches!(response, Response::Now(answer) if answer["action"] == "decline"));
    }

    /// Lets Codex make a plan in a turn of its own.
    fn plan(codex: &mut Conversation, turn: &str, text: &str) -> Vec<What> {
        let about = |more: Value| json!({ "threadId": "thread", "turn": more });
        codex.notice("turn/started", &about(json!({ "id": turn })));
        let item = json!({ "type": "plan", "id": "p", "text": text });
        let params = json!({ "threadId": "thread", "turnId": turn, "item": item });
        assert!(codex.notice("item/completed", &params).is_empty());
        let ended = about(json!({ "id": turn, "status": "completed" }));
        whats(codex.notice("turn/completed", &ended))
    }

    #[test]
    fn only_the_newest_plan_waits_and_a_failed_turn_takes_it_along() {
        let mut codex = conversation();
        codex.plans_only = true;
        finish(&mut codex, json!({ "id": "n1", "status": "completed" }));
        let asked = plan(&mut codex, "n2", "one");
        assert!(matches!(
            &asked[..],
            [What::Item(_), What::Asked(_), What::Ended(_)]
        ));
        let first = codex.waiting();

        let asked = plan(&mut codex, "n3", "two");
        assert!(matches!(&asked[1], What::Answered { request, .. } if *request == first[0]));
        assert_eq!(asked.len(), 5);
        assert_eq!(codex.waiting().len(), 1);
        assert!(codex.take_plan(&first[0]).is_none());

        // It can still be answered without the server, but not if a turn failed with it.
        assert!(codex.lost("gone").is_empty());
        assert_eq!(codex.waiting().len(), 1);
        codex.notice(
            "turn/started",
            &json!({ "threadId": "thread", "turn": { "id": "n4" } }),
        );
        let lost = whats(codex.lost("gone"));
        let [What::Item(Item::ToolCall(row)), What::Answered { .. }, ..] = &lost[..] else {
            panic!("{lost:?}");
        };
        assert_eq!(row.status, ToolStatus::Canceled);
        assert!(codex.waiting().is_empty());
    }

    #[test]
    fn a_plan_becomes_a_list_of_tasks() {
        let mut codex = conversation();
        let plan = json!({ "plan": [
            { "step": "one", "status": "completed" }, { "step": "two", "status": "inProgress" },
        ] });
        let shown = say(&mut codex, "turn/plan/updated", plan);
        let [What::Item(Item::Todo { items })] = &shown[..] else {
            panic!("{shown:?}");
        };
        assert!(items[0].completed && !items[1].completed);
        assert_eq!(items[1].status.as_deref(), Some("in_progress"));
    }

    #[test]
    fn only_the_first_shorter_conversation_after_the_users_wish_is_theirs() {
        let mut codex = conversation();
        codex.compacts(true);
        codex.compacts(true);
        codex.compacts(false);
        let item = |id: &str| json!({ "item": { "type": "contextCompaction", "id": id } });
        let row = |started, by_user| vec![What::Item(compaction_for(started, by_user))];
        assert_eq!(say(&mut codex, "item/started", item("a")), row(true, true));
        assert_eq!(say(&mut codex, "item/started", item("b")), row(true, false));
        assert_eq!(
            say(&mut codex, "item/completed", item("a")),
            row(false, true)
        );
        // Some versions of Codex do not end the last one.
        let ended = finish(&mut codex, json!({ "id": "n1", "status": "completed" }));
        assert_eq!(ended[..1], row(false, false));
        assert!(matches!(ended[1], What::Ended(_)));
    }

    #[test]
    fn a_helpers_question_outlives_the_turn() {
        let mut codex = conversation();
        let params = json!({
            "threadId": "helper", "turnId": "h1", "itemId": "x", "command": "ls",
        });
        let method = "item/commandExecution/requestApproval";
        codex.request(json!(1), method, &params);
        finish(&mut codex, json!({ "id": "n1", "status": "completed" }));
        assert_eq!(codex.waiting(), ["permission-x"]);
        // One that it asks without a turn of the agent counts too.
        let mut later = params.clone();
        later["itemId"] = "y".into();
        assert_eq!(codex.request(json!(2), method, &later).1, Response::Later);
        assert!(
            codex
                .answer("permission-y", &Answer::too_late("No"))
                .is_some()
        );
        later["threadId"] = "thread".into();
        assert_eq!(codex.request(json!(3), method, &later).1, Response::Refusal);

        codex.begin("t2", &Prompt::default());
        let native = json!({ "threadId": "thread", "turn": { "id": "n2" } });
        codex.notice("turn/started", &native);
        finish(&mut codex, json!({ "id": "n2", "status": "interrupted" }));
        assert!(codex.waiting().is_empty());
    }
}
