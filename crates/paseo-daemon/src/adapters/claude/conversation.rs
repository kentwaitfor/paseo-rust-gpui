//! Turns what Claude Code says into what happened in the agent's turns.

use std::collections::HashSet;
use std::path::PathBuf;

use indexmap::{IndexMap, IndexSet};
use paseo_core::agents::subagents::Status;
use paseo_core::agents::{Answer, Change, Outcome, Request, RequestKind, Saved};
use paseo_core::timeline::Item;
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;
use uuid::Uuid;

use super::background::Notice;
use super::details::{Call, Progress};
use super::going::Going;
use super::instructions::Instructions;
use super::replay::Replayed;
use super::requests::{self, Ask};
use super::rewind::Anchors;
use super::setup::Version;
use super::subagents::{self, Subagents};
use super::tasks::Tasks;
use super::text::{Text, is_noise};
use super::tools::{self, Tools};
use super::transcripts::is_own;
use super::usage::{Meter, Tokens};
use super::{ID, models, setup};
use crate::providers::{Event, ProviderError, What};

const INTERRUPTED: &str = "Interrupted";
const REQUEST_CANCELED: &str = "Permission request canceled";
const REPLACED_BY_MESSAGE: &str = "The user answered with a message instead of approving. Their \
                                   message follows.";
const FAILED: &str = "Claude run failed";
const BYPASS: &str = "bypassPermissions";
const PLAN: &str = "plan";

/// What a conversation starts with.
pub struct Start {
    pub cwd: String,
    pub mode: String,
    pub model: String,
    /// Of Claude Code.
    pub version: Option<Version>,
    /// Where Claude Code keeps its conversations.
    pub folder: PathBuf,
    /// See [`Conversation::metadata`].
    pub metadata: Map<String, Value>,
    pub instructions: Instructions,
    /// The earlier conversation, if it goes on.
    pub session: Option<String>,
    /// What is in it.
    pub earlier: Replayed,
}

pub struct Conversation {
    session: Option<String>,
    /// Claude Code has no conversation with this id yet, and begins one.
    is_new: bool,
    /// The user's messages that Claude Code saved before this conversation was opened, or copied.
    earlier: Vec<String>,
    /// The user's messages since then, and those that began a turn before.
    messages: Vec<String>,
    pub anchors: Anchors,
    metadata: Map<String, Value>,
    instructions: Instructions,
    mode: String,
    /// The mode before Claude began to plan.
    before_plan: Option<String>,
    model: String,
    version: Option<Version>,
    folder: PathBuf,
    /// The name of the model that Claude Code really uses.
    runtime_model: Option<String>,
    turn: Option<Turn>,
    /// Claude began to work on something, asked or not.
    working: bool,
    /// The turn that Claude will begin because a command in the background ended.
    announced: Option<String>,
    /// The result of a stopped turn is still to come.
    interrupted: bool,
    compacting: bool,
    /// Claude's words about an error. A failed turn shows them as its error instead.
    withheld: Vec<Item>,
    error_code: Option<String>,
    /// Claude Code does not have the earlier conversation.
    missing: bool,
    /// Claude Code began a turn, so it has the conversation.
    begun: bool,
    text: Text,
    tools: Tools,
    tasks: Tasks,
    tokens: Tokens,
    meter: Meter,
    waiting: IndexMap<String, Request>,
    /// Messages for the running turn that Claude has not read.
    unread: HashSet<String>,
    /// Messages of a stopped turn that Claude has not read and must not begin.
    taken_back: Vec<String>,
    seen: HashSet<String>,
    subagents: Subagents,
    going: Going,
}

struct Turn {
    id: String,
    /// The user began it.
    asked: bool,
    /// Something of it was shown.
    active: bool,
    /// Claude said something in it.
    spoke: bool,
}

/// The answers to requests, for Claude Code.
pub type Replies = Vec<(String, Value)>;

impl Conversation {
    pub fn new(start: Start) -> Self {
        let tokens = Tokens::new(models::context_window(&start.model));
        Self {
            begun: start.session.is_some(),
            session: start.session,
            is_new: false,
            earlier: start.earlier.messages(),
            messages: start.earlier.anchors.names().cloned().collect(),
            anchors: start.earlier.anchors,
            metadata: start.metadata,
            instructions: start.instructions,
            before_plan: Some(start.mode.clone()).filter(|mode| mode != PLAN),
            mode: start.mode,
            model: start.model,
            version: start.version,
            folder: start.folder,
            runtime_model: None,
            turn: None,
            working: false,
            announced: None,
            interrupted: false,
            compacting: false,
            withheld: vec![],
            error_code: None,
            missing: false,
            text: Text::default(),
            tools: Tools::new(start.cwd),
            tasks: start.earlier.tasks,
            tokens,
            meter: Meter::default(),
            waiting: IndexMap::new(),
            unread: HashSet::new(),
            taken_back: vec![],
            seen: HashSet::new(),
            subagents: Subagents::new(start.earlier.helpers),
            going: Going::default(),
        }
    }

    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    /// See the field.
    pub fn is_new(&self) -> bool {
        self.is_new
    }

    pub fn mode(&self) -> &str {
        &self.mode
    }

    pub fn is_missing(&self) -> bool {
        self.missing
    }

    pub fn runs(&self, turn: &str) -> bool {
        self.turn.as_ref().is_some_and(|current| current.id == turn)
    }

    fn event(&self, what: What) -> Event {
        let turn = self.turn.as_ref().map(|turn| turn.id.clone());
        Event {
            turn: turn.unwrap_or_default(),
            what,
        }
    }

    fn events(&self, news: Vec<What>) -> Vec<Event> {
        news.into_iter().map(|what| self.event(what)).collect()
    }

    fn items(&self, items: Vec<Item>) -> Vec<Event> {
        items
            .into_iter()
            .map(|item| self.event(What::Item(item)))
            .collect()
    }

    /// Begins a turn for the user's message.
    pub fn begin(&mut self, turn: &str) -> Vec<Event> {
        let events = self.complete_unasked();
        self.announced = None;
        self.withheld.clear();
        self.tokens.begin_turn();
        self.turn = Some(Turn {
            id: turn.into(),
            asked: true,
            active: false,
            spoke: false,
        });
        events
    }

    /// Notes a message that begins a turn, before Claude gets it.
    pub fn asks(&mut self, message: &str) {
        self.anchors.asked(message);
        self.messages.push(message.into());
    }

    /// The user's messages, in the order in which a typed `/rewind` tries them. As in Paseo, those
    /// that were saved before the conversation was opened go first.
    pub fn newest_messages(&self) -> Vec<String> {
        let all = self.earlier.iter().rev().chain(self.messages.iter().rev());
        all.cloned().collect::<IndexSet<_>>().into_iter().collect()
    }

    /// Ends a turn that Claude knows nothing of.
    pub fn finish(&mut self, turn: &str, said: Option<Item>, outcome: Outcome) -> Vec<Event> {
        if !self.runs(turn) {
            return vec![];
        }
        let mut events = self.items(said.into_iter().collect());
        self.end(outcome, &mut events);
        events
    }

    /// Goes on in a copy of the conversation, or in a new one if there is none.
    pub fn go_on_in(&mut self, id: &str, copy: Option<Replayed>) {
        let before = self.session.replace(id.into());
        self.is_new = copy.is_none();
        self.begun = copy.is_some();
        let copied = copy.is_some();
        let copy = copy.unwrap_or_default();
        self.earlier = copy.messages();
        self.messages = copy.anchors.names().cloned().collect();
        self.anchors = copy.anchors;
        self.tasks = copy.tasks;
        self.seen.clear();
        match before.filter(|_| copied) {
            Some(before) => self.instructions.copied(&before, id),
            None => self.instructions.forget(),
        }
    }

    /// Takes back [`Conversation::begin`], because the message could not be given to Claude.
    pub fn abandon(&mut self, turn: &str) {
        if self.runs(turn) {
            self.turn = None;
        }
    }

    /// Notes a message for the running turn, which also counts as the answer to every request.
    pub fn steer(&mut self, message: String) -> (Vec<Event>, Replies) {
        self.messages.push(message.clone());
        self.unread.insert(message);
        let mut events = vec![];
        let mut replies = vec![];
        for (id, request) in std::mem::take(&mut self.waiting) {
            replies.push((id, self.refuse(&request, REPLACED_BY_MESSAGE, &mut events)));
        }
        (events, replies)
    }

    fn refuse(&self, request: &Request, why: &str, events: &mut Vec<Event>) -> Value {
        let answer = Answer::too_late(why);
        events.extend(self.denied(request, &answer));
        events.push(self.answered(&request.id, answer));
        json!({ "behavior": "deny", "message": why })
    }

    /// Ends the turn before Claude does. `None` if it is over.
    pub fn cancel(&mut self, turn: &str) -> Option<Vec<Event>> {
        let asked = self
            .turn
            .as_ref()
            .filter(|current| current.id == turn)?
            .asked;
        self.interrupted = self.working;
        self.taken_back.extend(self.unread.drain());
        if !asked {
            let mut events = self.stop_calls();
            events.extend(self.complete_unasked());
            return Some(events);
        }
        let mut events = self.withdraw_all();
        let reason = INTERRUPTED.into();
        self.give_up(Outcome::Canceled { reason }, &mut events);
        Some(events)
    }

    /// The messages that go with the turns that were stopped since the last time.
    pub fn taken_back(&mut self) -> Vec<String> {
        std::mem::take(&mut self.taken_back)
    }

    fn withdraw_all(&mut self) -> Vec<Event> {
        let waiting = std::mem::take(&mut self.waiting);
        let canceled = |id: &String| self.answered(id, Answer::too_late(REQUEST_CANCELED));
        waiting.keys().map(canceled).collect()
    }

    fn answered(&self, request: &str, answer: Answer) -> Event {
        self.event(What::Answered {
            request: request.into(),
            answer,
        })
    }

    /// Gives up the calls that will get no result, and the helpers that end with the turn.
    fn stop_calls(&mut self) -> Vec<Event> {
        let tools = self.tools.cancel();
        let mut events = self.items(tools.into_iter().map(Item::from).collect());
        let stopped = self.subagents.turn_stopped();
        events.extend(self.events(stopped));
        events
    }

    /// Ends the turn, and with it the calls that will get no result.
    fn give_up(&mut self, outcome: Outcome, events: &mut Vec<Event>) {
        events.extend(self.stop_calls());
        self.end(outcome, events);
    }

    fn end(&mut self, outcome: Outcome, events: &mut Vec<Event>) {
        let rest = self.text.end_turn();
        events.extend(self.items(rest));
        events.push(self.event(What::Ended(outcome)));
        self.turn = None;
        self.compacting = false;
    }

    fn complete_unasked(&mut self) -> Vec<Event> {
        let mut events = vec![];
        if self.turn.as_ref().is_some_and(|turn| !turn.asked) {
            let outcome = Outcome::Completed {
                usage: None,
                metrics: vec![],
            };
            self.end(outcome, &mut events);
        }
        events
    }

    /// Claude Code ended. A turn that still runs fails. `words` is what it wrote for people.
    pub fn lost(&mut self, error: Option<&str>, words: &str) -> Vec<Event> {
        let mut events = self.withdraw_all();
        let helpers = self.subagents.lost();
        let mut helpers = self.events(helpers);
        if self.turn.is_some() {
            events.append(&mut helpers);
            let why = error.unwrap_or("Claude stream ended before terminal result");
            let failed = self.broken(why, words);
            self.give_up(failed, &mut events);
        } else if let Some(error) = error {
            // Nobody else would notice that work in the background is over.
            let why = error
                .strip_prefix("Claude Code process ")
                .map(|why| why.replace("terminated by signal", "signal"))
                .map(|why| why.replace("exited with code", "exit code"));
            let error = format!(
                "Claude stopped unexpectedly ({}). Any background shells, monitors or other work \
                 it had running were terminated with it.",
                why.as_deref().unwrap_or(error)
            );
            events.push(self.event(What::Ended(self.broken(&error, words))));
        }
        self.tools.cancel();
        // The failure goes first. Otherwise the agent seems to be done for a moment.
        events.extend(helpers);
        events.extend(self.nothing_goes_on());
        self.going = Going::lost();
        events
    }

    /// The failure if the program is gone. What it wrote for people helps to find the reason.
    fn broken(&self, why: &str, words: &str) -> Outcome {
        let sign = self.missing_sign(why).or_else(|| self.missing_sign(words));
        let other = |line: &&str| sign.as_deref() != Some(line.trim());
        let details = words.lines().filter(other).collect::<Vec<_>>().join("\n");
        let details = Some(details.trim().to_owned());
        Outcome::Failed {
            error: self.explain(why, words),
            code: exit_code(why),
            details: details.filter(|details| !details.is_empty()),
        }
    }

    /// Makes an error out of what Claude Code and the SDK said.
    pub fn explain(&self, why: &str, words: &str) -> String {
        let why = Some(why.trim())
            .filter(|why| !why.is_empty())
            .unwrap_or(FAILED);
        let said = match self.missing_sign(why) {
            Some(_) => Some(why.to_owned()),
            None => self.missing_sign(words),
        };
        match said {
            Some(said) => format!("{said} (Claude config dir: {})", self.folder.display()),
            None => why.into(),
        }
    }

    /// What Claude Code says if it does not have the conversation.
    fn missing_sign(&self, text: &str) -> Option<String> {
        let session = self.session.as_deref()?;
        let sign = format!("No conversation found with session ID: {session}");
        text.lines()
            .any(|line| line.trim().ends_with(&sign))
            .then_some(sign)
    }

    /// Whatever the program still had to say is not coming any more.
    pub fn restarts(&mut self) -> Vec<Event> {
        self.missing = false;
        self.working = false;
        self.interrupted = false;
        self.announced = None;
        self.unread.clear();
        self.taken_back.clear();
        // The next program counts from the start.
        self.meter = Meter::default();
        if !self.begun && !self.is_new {
            // It was stopped before it saved anything.
            self.session = None;
        }
        let lost = self.subagents.lost();
        let mut events = self.events(lost);
        events.extend(self.nothing_goes_on());
        events
    }

    /// The work in the background ended with its program.
    fn nothing_goes_on(&mut self) -> Option<Event> {
        let next = match self.going.is_lost() {
            true => Going::lost(),
            false => Going::default(),
        };
        let had_list = std::mem::replace(&mut self.going, next).is_told();
        had_list.then(|| self.event(What::Background(None)))
    }

    /// Takes over how hard a helper thinks.
    pub fn thinks(&mut self, helper: &str, effort: &str) -> Vec<Event> {
        let news = self.subagents.thinks(helper, effort);
        self.events(news)
    }

    /// The message for the running turn did not reach Claude.
    pub fn not_sent(&mut self, message: &str) {
        self.unread.remove(message);
    }

    /// Takes a request for permission. A reply is there if the user need not be asked.
    pub fn asked(&mut self, ask: Ask<'_>) -> (Vec<Event>, Option<Value>) {
        if self.mode == BYPASS && ask.is_covered_by_bypass() {
            let mut reply = json!({ "behavior": "allow", "updatedInput": ask.input });
            if let Some(call) = ask.options["toolUseID"].as_str() {
                reply["toolUseID"] = call.into();
            }
            return (vec![], Some(reply));
        }
        if let Some(turn) = &mut self.turn {
            turn.active = true;
        }
        let request = ask.request(self.before_plan.as_deref());
        let mut events = vec![self.event(What::Asked(Box::new(request.clone())))];
        if !self.unread.is_empty() {
            let reply = self.refuse(&request, REPLACED_BY_MESSAGE, &mut events);
            return (events, Some(reply));
        }
        self.waiting.insert(request.id.clone(), request);
        (events, None)
    }

    /// Claude no longer needs an answer.
    pub fn withdrawn(&mut self, request: &str) -> Option<Event> {
        self.waiting.shift_remove(request)?;
        Some(self.answered(request, Answer::too_late(REQUEST_CANCELED)))
    }

    /// Checks an answer, and says which mode Claude must be in before it hears it.
    pub fn check(&self, request: &str, answer: &Answer) -> Result<Option<String>, String> {
        let asked = self.waiting(request)?;
        requests::reply(asked, answer)?;
        Ok(match answer {
            Answer::Allow {
                selected_action_id, ..
            } if asked.kind == RequestKind::Plan => {
                let (action, before) = (selected_action_id.as_deref(), self.before_plan.as_deref());
                Some(requests::mode_after_plan(action, before))
            }
            _ => None,
        })
    }

    fn waiting(&self, request: &str) -> Result<&Request, String> {
        let asked = self.waiting.get(request);
        asked.ok_or_else(|| format!("No pending permission request with id '{request}'"))
    }

    pub fn answer(
        &mut self,
        request: &str,
        answer: &Answer,
    ) -> Result<(Vec<Event>, Value), String> {
        let reply = requests::reply(self.waiting(request)?, answer)?;
        let mut events = vec![];
        if let Some(asked) = self.waiting.shift_remove(request) {
            let row = match answer {
                Answer::Deny { .. } => self.denied(&asked, answer),
                Answer::Allow { .. } if asked.kind == RequestKind::Plan => {
                    let done = Progress::Completed {
                        output: Value::Null,
                        result: &Value::Null,
                    };
                    Some(self.row(&asked, done, None))
                }
                Answer::Allow { .. } => None,
            };
            events.extend(row);
        }
        events.push(self.answered(request, answer.clone()));
        Ok((events, reply))
    }

    /// The row of a refused call. Claude reports it later, but the user sees it at once.
    fn denied(&self, request: &Request, answer: &Answer) -> Option<Event> {
        let Answer::Deny {
            selected_action_id,
            message,
            ..
        } = answer
        else {
            return None;
        };
        let why = message.as_deref().unwrap_or("Permission denied");
        match request.kind {
            RequestKind::Tool => {
                let failed = Progress::Failed(json!({ "message": why }));
                Some(self.row(request, failed, None))
            }
            RequestKind::Plan => {
                let action = selected_action_id.as_deref().unwrap_or("reject");
                Some(self.row(request, Progress::Failed(why.into()), Some(action)))
            }
            _ => None,
        }
    }

    fn row(&self, request: &Request, progress: Progress<'_>, action: Option<&str>) -> Event {
        let metadata = request.metadata.as_ref();
        let call = metadata.and_then(|metadata| metadata.get("toolUseId")?.as_str());
        let input = request.input.clone().map_or(Value::Null, Value::Object);
        let call = Call {
            id: call.unwrap_or(&request.id),
            tool: &request.name,
            input: &input,
        };
        let mut row = call.shown(progress);
        if let Some(action) = action {
            let metadata = row.metadata.get_or_insert_default();
            metadata.insert("actionId".into(), action.into());
        }
        self.event(What::Item(row.into()))
    }

    /// Notes the mode that Claude is in. Returns the change, if it is one.
    pub fn changed_mode(&mut self, mode: &str) -> Option<Event> {
        let before = std::mem::replace(&mut self.mode, mode.into());
        if mode != PLAN {
            self.before_plan = Some(mode.into());
        }
        (before != mode).then(|| self.event(What::Mode(mode.into())))
    }

    /// Whether something runs, asked or not.
    pub fn has_turn(&self) -> bool {
        self.turn.is_some()
    }

    /// Takes over a change that Claude Code accepted.
    pub fn change(&mut self, change: &Change) {
        match change {
            // This is saved apart from the rest.
            Change::Mode(mode) => {
                self.changed_mode(mode);
                return;
            }
            Change::Model(model) => {
                self.model = model.clone().unwrap_or_default();
                self.tokens.limit = models::context_window(&self.model);
                self.runtime_model = None;
            }
            Change::Thinking(_) | Change::Options(_) => {}
        }
        change.note(&mut self.metadata, false);
    }

    /// Another program started for the conversation.
    pub fn started(&mut self) {
        self.going = Going::default();
    }

    /// Notes that the program gets the message of a turn. `false` if the turn is over.
    pub fn sends(&mut self, turn: &str) -> bool {
        let runs = self.runs(turn);
        if runs {
            self.going.asked();
        }
        runs
    }

    /// Claude has none of the messages any more that were stopped.
    pub fn forgot_messages(&mut self) {
        if self.turn.is_none() && !self.working {
            self.going.taken_back();
        }
    }

    /// See [`Going::stops`].
    pub fn stops(&mut self, timers: Option<u64>) {
        self.going.stops(timers);
    }

    /// Whether nothing goes on or waits that ends with the program.
    pub fn can_stop(&self) -> bool {
        let is_busy = self.turn.is_some() || self.working || self.interrupted;
        let waits =
            !self.unread.is_empty() || !self.taken_back.is_empty() || !self.waiting.is_empty();
        !is_busy && !waits && self.going.can_stop()
    }

    /// See [`Going::stop`].
    pub fn stop_work(&mut self, task: &str) -> Result<oneshot::Receiver<String>, ProviderError> {
        self.going.stop(task)
    }

    /// Takes over one of the Agent SDK's messages.
    pub fn message(&mut self, message: &Value) -> Vec<Event> {
        let going = self.going.look(message);
        let mut events = self.happened(message);
        events.extend(going.map(|all| self.event(What::Background(Some(all)))));
        events
    }

    fn happened(&mut self, message: &Value) -> Vec<Event> {
        let kind = message["type"].as_str().unwrap_or_default();
        let part = message["subtype"].as_str().unwrap_or_default();
        if let Some(parent) = message["parent_tool_use_id"].as_str() {
            let news = self.subagents.said(message, parent, &self.tools);
            let event = |(turn, what): subagents::News| {
                let event = self.event(what);
                Event {
                    turn: turn.unwrap_or(event.turn),
                    ..event
                }
            };
            return news.into_iter().map(event).collect();
        }
        if kind == "user" && message["isReplay"] == true && message["origin"]["kind"] != "plugin" {
            return vec![];
        }
        if (kind, part) == ("system", "session_state_changed") {
            if message["state"] != "idle" {
                return vec![];
            }
            self.working = false;
            return self.complete_unasked();
        }
        self.follow_commands(message, kind, part);
        let mut events = vec![];
        if kind == "result" && !self.expects(message) {
            return events;
        }
        self.anchors.look(message);
        if (kind, part) == ("system", "init") {
            self.begun = true;
            self.working = true;
            self.interrupted = false;
            if self.turn.is_none() {
                events.push(self.begin_unasked());
            }
        }
        if kind == "assistant" || kind == "user" {
            let tasks = self.tasks.look(message);
            events.extend(self.items(tasks.into_iter().collect()));
        }
        if kind == "system" {
            let news = self.subagents.announced(part, message, &self.tools);
            events.extend(self.events(news));
        }
        if kind != "system" || part == "init" {
            self.follow_session(message, &mut events);
        }
        let before = events.len();
        match kind {
            "system" => self.system(part, message, &mut events),
            "user" => {
                self.release(&mut events);
                let items = self.user(message);
                events.extend(items);
                let done = self.subagents.answered(message);
                events.extend(self.events(done));
                self.error_code = None;
            }
            "assistant" => {
                self.assistant(message, &mut events);
                let done = self.subagents.answered(message);
                events.extend(self.events(done));
            }
            "stream_event" => {
                self.release(&mut events);
                self.piece(&message["event"], &mut events);
            }
            "rate_limit_event" if message["rate_limit_info"]["status"] == "rejected" => {
                self.error_code = self.turn.is_some().then(|| "rate_limit".into());
            }
            "result" => self.result(message, &mut events),
            _ => {}
        }
        self.note_activity(&events[before..]);
        events
    }

    fn note_activity(&mut self, events: &[Event]) {
        let Some(turn) = &mut self.turn else {
            return;
        };
        for event in events {
            if let What::Item(item) = &event.what {
                turn.active = true;
                turn.spoke |= matches!(item, Item::AssistantMessage { .. });
            }
        }
    }

    /// Follows which messages Claude reads, and what it does between turns.
    fn follow_commands(&mut self, message: &Value, kind: &str, part: &str) {
        let state = message["state"].as_str().unwrap_or_default();
        let lifecycle = kind == "command_lifecycle" || part == "command_lifecycle";
        if lifecycle && state != "queued" {
            if let Some(command) = message["command_uuid"].as_str() {
                self.unread.remove(command);
            }
            self.working |= state == "started";
        }
        if self.turn.is_none() {
            let id = |name: &str| message[name].as_str();
            // Claude Code tells a helper itself about the commands of that helper.
            let of_helper = || self.subagents.owner(id("task_id"), id("tool_use_id"));
            if part == "task_notification" && of_helper().is_none() {
                self.announced = Some(new_turn());
            } else if lifecycle && state == "started" {
                self.announced = None;
            }
        }
    }

    /// Whether a result belongs to the current turn, and not to one that was stopped.
    fn expects(&mut self, result: &Value) -> bool {
        self.working = false;
        let success = result["subtype"] == "success";
        let stopped = std::mem::take(&mut self.interrupted);
        let mut errors = errors(result);
        if !success && (stopped || errors.any(says_aborted)) {
            return false;
        }
        let Some(turn) = &self.turn else {
            return false;
        };
        !stopped || (turn.asked && turn.active)
    }

    fn begin_unasked(&mut self) -> Event {
        let id = self.announced.take().unwrap_or_else(new_turn);
        self.tokens.begin_turn();
        self.turn = Some(Turn {
            id,
            asked: false,
            active: false,
            spoke: false,
        });
        self.event(What::Began)
    }

    fn follow_session(&mut self, message: &Value, events: &mut Vec<Event>) {
        let id = message["session_id"].as_str().unwrap_or_default().trim();
        if id.is_empty() {
            return;
        }
        self.is_new = false;
        if self.session.as_deref() == Some(id) {
            return;
        }
        let before = self.session.replace(id.into());
        if before.is_none() {
            self.instructions.recorded(id);
        }
        if let Some(before) = before {
            // One of the user's own hooks can do this.
            let text = format!("Claude switched to a new session: {before} -> {id}");
            let message_id = None;
            events.push(self.event(What::Item(Item::AssistantMessage { text, message_id })));
        }
        events.push(self.event(What::Saved(self.saved(id))));
    }

    pub fn saved(&self, id: &str) -> Saved {
        let mut metadata = self.metadata.clone();
        metadata.insert("modeId".into(), self.mode.as_str().into());
        self.instructions.note(id, &mut metadata);
        Saved {
            id: id.into(),
            native_handle: Some(id.into()),
            metadata,
        }
    }

    /// What Claude Code starts with, and what to save about it.
    pub fn system_prompt(&mut self) -> (Value, Vec<Event>) {
        if let Some(id) = self.session.as_deref().filter(|_| self.is_new) {
            let prompt = self.instructions.system_prompt(None);
            self.instructions.recorded(id);
            let saved = What::Remembered(self.saved(id));
            return (prompt, vec![self.event(saved)]);
        }
        let session = self.session.as_deref();
        let prompt = self.instructions.system_prompt(session);
        let replaced = !prompt["snapshot"].is_null();
        let saved = session
            .filter(|_| replaced)
            .map(|id| self.event(What::Remembered(self.saved(id))));
        (prompt, saved.into_iter().collect())
    }

    fn system(&mut self, part: &str, message: &Value, events: &mut Vec<Event>) {
        let mode = message["permissionMode"].as_str();
        let mode = mode.filter(|mode| setup::is_mode(mode));
        match part {
            "init" => {
                events.extend(mode.and_then(|mode| self.changed_mode(mode)));
                let Some(model) = message["model"].as_str().filter(|model| !model.is_empty())
                else {
                    return;
                };
                if self.model.is_empty()
                    && let Some(id) = models::id(model)
                {
                    self.model = id.into();
                    self.metadata.insert("model".into(), id.into());
                    let settings = setup::settings(id, self.version);
                    let id = id.into();
                    events.push(self.event(What::Model { id, settings }));
                }
                if self.runtime_model.as_deref() != Some(model) {
                    self.tokens.limit = models::context_window(model).or(self.tokens.limit);
                    self.runtime_model = Some(model.into());
                    events.push(self.event(What::Fact {
                        name: "runtimeModel".into(),
                        value: model.into(),
                    }));
                }
            }
            "status" => {
                events.extend(mode.and_then(|mode| self.changed_mode(mode)));
                // Claude Code repeats this while it goes on.
                if message["status"] == "compacting" && !self.compacting {
                    self.compacting = true;
                    let row = json!({ "type": "compaction", "status": "loading" });
                    events.push(self.other(row));
                }
            }
            "compact_boundary" => {
                self.compacting = false;
                events.push(self.event(What::Item(compacted(message))));
                let left = count(compaction(message), ["postTokens", "post_tokens"]);
                let usage = self.tokens.compacted(left);
                events.push(self.event(What::Used(usage)));
            }
            "task_notification" => {
                let notice = Notice::from_system(message);
                let tool = notice
                    .call
                    .as_deref()
                    .and_then(|call| self.tools.name(call));
                let helper = matches!(tool, Some("Task" | "Agent" | "Workflow"));
                if helper || self.is_helper(&notice) {
                    return;
                }
                let owner = self.owner(&notice);
                if let Some(owner) = owner.map(str::to_owned) {
                    let row = notice.shown().into();
                    events.push(self.event(subagents::said(&owner, row)));
                } else {
                    let mut event = self.event(What::Item(notice.shown().into()));
                    if let Some(announced) = &self.announced {
                        event.turn.clone_from(announced);
                    }
                    events.push(event);
                }
            }
            "notification" => {
                let urgent = ["high", "immediate"]
                    .iter()
                    .any(|p| message["priority"] == *p);
                let text = message["text"].as_str().unwrap_or_default();
                // The keys only work in the terminal.
                let hook = message["key"] == "stop-hook-error";
                let short = text.strip_suffix(" · ctrl+o to see").filter(|_| hook);
                events.push(self.other(json!({
                    "type": "notification",
                    "level": if urgent { "warning" } else { "info" },
                    "message": short.unwrap_or(text),
                })));
            }
            _ => {}
        }
    }

    fn is_helper(&self, notice: &Notice) -> bool {
        let task = notice.task.as_ref();
        task.is_some_and(|task| self.subagents.is_task(task))
    }

    /// The helper that a notice is meant for.
    fn owner(&self, notice: &Notice) -> Option<&str> {
        let (task, call) = (notice.task.as_deref(), notice.call.as_deref());
        self.subagents.owner(task, call)
    }

    /// A row of a kind that only the apps know.
    fn other(&self, row: Value) -> Event {
        let row = row.as_object().cloned().unwrap_or_default();
        self.event(What::Item(Item::Other(row)))
    }

    /// Tells the user something that Claude does not know.
    pub fn warn(&self, message: String) -> Event {
        self.other(json!({ "type": "notification", "level": "warning", "message": message }))
    }

    /// Shows what Claude said about an error, now that the turn goes on.
    fn release(&mut self, events: &mut Vec<Event>) {
        let withheld = std::mem::take(&mut self.withheld);
        events.extend(self.items(withheld));
    }

    fn assistant(&mut self, message: &Value, events: &mut Vec<Event>) {
        let error = message["error"].as_str().filter(|error| !error.is_empty());
        self.error_code = error.filter(|_| self.turn.is_some()).map(str::to_owned);
        if error.is_none() {
            self.release(events);
        }
        let blocks = message["message"]["content"].as_array();
        let mut rows = vec![];
        for block in blocks.into_iter().flatten() {
            rows.extend(self.tool(block, &Value::Null));
        }
        events.extend(self.items(rows));
        let text = self.text.whole(message);
        match error {
            Some(_) => self.withheld.extend(text),
            None => events.extend(self.items(text)),
        }
    }

    fn tool(&mut self, block: &Value, result: &Value) -> Option<Item> {
        let call = if tools::is_call(block) {
            self.tools.called(block)
        } else if tools::is_result(block) {
            let input = block["tool_use_id"].as_str();
            let input = input.and_then(|id| self.tools.input(id)).cloned();
            let call = self.tools.finished(block, result);
            if let Some(call) = &call {
                let turn = self.turn.as_ref().map(|turn| &*turn.id);
                self.subagents.settled(call, input, turn);
            }
            call
        } else {
            None
        };
        call.map(Item::from)
    }

    fn piece(&mut self, event: &Value, events: &mut Vec<Event>) {
        if let Some(usage) = self.tokens.piece(event) {
            events.push(self.event(What::Used(usage)));
        }
        let index = event["index"].as_u64().unwrap_or_default();
        let row = match event["type"].as_str().unwrap_or_default() {
            "content_block_start" => {
                self.tools.begins(index, &event["content_block"]);
                self.tool(&event["content_block"], &Value::Null)
            }
            "content_block_delta" if event["delta"]["type"] == "input_json_delta" => {
                let piece = event["delta"]["partial_json"].as_str();
                let call = self.tools.more_input(index, piece.unwrap_or_default());
                call.map(Item::from)
            }
            "content_block_stop" => {
                self.tools.ends(index);
                None
            }
            _ => None,
        };
        events.extend(self.items(row.into_iter().collect()));
        let text = self.text.piece(event);
        events.extend(self.items(text));
    }

    fn user(&mut self, message: &Value) -> Vec<Event> {
        if is_own(message) || message["isCompactSummary"] == true {
            return vec![];
        }
        let id = message["uuid"].as_str().filter(|id| !id.is_empty());
        if id.is_some_and(|id| !self.seen.insert(id.into())) {
            return vec![];
        }
        if let Some(notice) = Notice::from_user(message) {
            if self.is_helper(&notice) {
                return vec![];
            }
            let owner = self.owner(&notice).filter(|_| notice.task.is_some());
            let owner = owner.map(str::to_owned);
            let row = notice.shown().into();
            return vec![self.event(match owner {
                Some(owner) => subagents::said(&owner, row),
                None => What::Item(row),
            })];
        }
        let said = |text: String| Item::UserMessage {
            text,
            message_id: id.map(str::to_owned),
            client_message_id: None,
            images: vec![],
        };
        let content = &message["message"]["content"];
        let blocks = || content.as_array().into_iter().flatten();
        let mut items: Vec<_> = written_by_user(content).map(said).into_iter().collect();
        // Claude Code's own form of the result does not say which call it is for.
        let results = blocks()
            .filter(|block| block["type"] == "tool_result")
            .count();
        let null = Value::Null;
        for block in blocks() {
            let own_form = results == 1 && block["type"] == "tool_result";
            let result = if own_form {
                &message["tool_use_result"]
            } else {
                &null
            };
            items.extend(self.tool(block, result));
        }
        self.items(items)
    }

    fn result(&mut self, message: &Value, events: &mut Vec<Event>) {
        let code = self.error_code.take();
        let model = self
            .runtime_model
            .clone()
            .unwrap_or_else(|| self.model.clone());
        let model = Some(&*model).filter(|model| !model.is_empty());
        let (metrics, whole) = self.meter.result(message, model);
        let usage = self.tokens.result(message, model);
        let text = message["result"].as_str().unwrap_or_default().trim();
        let success = message["subtype"] == "success";
        if success && message["is_error"] == true {
            let withheld = std::mem::take(&mut self.withheld);
            let withheld = withheld.iter().filter_map(Item::streamed_text);
            let withheld = withheld.collect::<Vec<_>>().join("\n");
            let mut why = [text, withheld.trim()].into_iter();
            let why = why.find(|why| !why.is_empty()).unwrap_or(FAILED);
            let failure = self.failure(why, code);
            events.extend(usage.map(|usage| self.event(What::Used(usage))));
            self.end_helpers(Status::Failed, events);
            self.end(failure, events);
        } else if success {
            let released = !self.withheld.is_empty();
            self.release(events);
            self.end_helpers(Status::Completed, events);
            // Claude Code answers its own commands without the model.
            let silent = message["usage"]["output_tokens"] == 0 && !released;
            if silent && !text.is_empty() && self.turn.as_ref().is_some_and(|turn| !turn.spoke) {
                events.push(self.event(What::Item(Item::AssistantMessage {
                    text: text.into(),
                    message_id: message["uuid"].as_str().map(str::to_owned),
                })));
            }
            self.end(Outcome::Completed { usage, metrics }, events);
        } else {
            self.release(events);
            events.extend(usage.map(|usage| self.event(What::Used(usage))));
            let errors: Vec<_> = errors(message).collect();
            let never_ran = |error: &str| {
                let error = error.to_lowercase();
                error.contains("the turn was stopped before its prompt was checked")
            };
            let asked = self.turn.as_ref().is_some_and(|turn| turn.asked);
            if !asked && errors.iter().any(|error| never_ran(error)) {
                let reason = INTERRUPTED.into();
                self.end_helpers(Status::Canceled, events);
                self.end(Outcome::Canceled { reason }, events);
            } else {
                self.end_helpers(Status::Failed, events);
                let mut why = errors.join("\n");
                if why.is_empty() {
                    why = FAILED.into();
                }
                let failure = self.failure(&why, code);
                if self.missing {
                    self.give_up(failure, events);
                } else {
                    self.end(failure, events);
                }
            }
        }
        if !whole.is_empty() {
            events.push(self.event(What::Measured(whole)));
        }
    }

    fn end_helpers(&mut self, status: Status, events: &mut Vec<Event>) {
        let ended = self.subagents.turn_ended(status);
        events.extend(self.events(ended));
    }

    fn failure(&mut self, why: &str, code: Option<String>) -> Outcome {
        self.missing = self.missing_sign(why).is_some();
        let error = self.explain(why, "");
        Outcome::Failed {
            code: exit_code(&error).or(code),
            error,
            details: None,
        }
    }

    /// What is saved with a conversation, apart from the mode.
    pub fn metadata(cwd: &str, model: &str, thinking: Option<&str>) -> Map<String, Value> {
        let mut metadata = Map::from_iter([
            ("provider".to_owned(), ID.into()),
            ("cwd".to_owned(), cwd.into()),
        ]);
        if !model.is_empty() {
            metadata.insert("model".into(), model.into());
        }
        if let Some(thinking) = thinking {
            metadata.insert("thinkingOptionId".into(), thinking.into());
        }
        metadata
    }
}

/// The facts about a conversation that Claude made shorter.
/// What the user wrote in a message, without what Claude Code added.
pub fn written_by_user(content: &Value) -> Option<String> {
    if let Some(text) = content.as_str() {
        return (!text.is_empty() && !is_noise(text)).then(|| text.into());
    }
    let blocks = content.as_array().into_iter().flatten();
    let texts = blocks.filter(|block| block["type"] == "text");
    let texts = texts.filter_map(|block| block["text"].as_str());
    let texts = texts.map(str::trim);
    let texts: Vec<_> = texts
        .filter(|text| !text.is_empty() && !is_noise(text))
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n\n"))
}

fn compaction(message: &Value) -> &Value {
    let names = ["compact_metadata", "compactMetadata", "compactionMetadata"];
    let mut facts = names.iter().map(|name| &message[*name]);
    facts
        .find(|facts| facts.is_object())
        .unwrap_or(&Value::Null)
}

fn count(facts: &Value, names: [&str; 2]) -> Option<u64> {
    names.iter().find_map(|name| facts[*name].as_u64())
}

/// The row that says so.
pub fn compacted(message: &Value) -> Item {
    let facts = compaction(message);
    let manual = facts["trigger"] == "manual";
    let mut row = Map::from_iter([
        ("type".to_owned(), "compaction".into()),
        ("status".to_owned(), "completed".into()),
        (
            "trigger".to_owned(),
            if manual { "manual" } else { "auto" }.into(),
        ),
    ]);
    if let Some(before) = count(facts, ["preTokens", "pre_tokens"]) {
        row.insert("preTokens".into(), before.into());
    }
    Item::Other(row)
}

fn new_turn() -> String {
    format!("autonomous-turn-{}", Uuid::new_v4())
}

fn errors(result: &Value) -> impl Iterator<Item = &str> {
    let errors = result["errors"].as_array().into_iter().flatten();
    errors.filter_map(Value::as_str)
}

fn says_aborted(error: &str) -> bool {
    let mut words = error.split(|c: char| !c.is_alphanumeric() && c != '_');
    words.any(|word| word.eq_ignore_ascii_case("aborted"))
}

/// The number in a text such as "exited with code 1".
fn exit_code(error: &str) -> Option<String> {
    let words: Vec<_> = error.split_whitespace().collect();
    words.windows(2).find_map(|pair| {
        let digits = pair[1].trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        let is_code = pair[0].eq_ignore_ascii_case("code");
        let number = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
        (is_code && number).then(|| digits.into())
    })
}

#[cfg(test)]
mod tests;
