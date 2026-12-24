//! The helpers that Antigravity starts. The protocol tells only that the agent called them. What
//! they do is in files that the program writes, so those are read while a helper works.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use jiff::Timestamp;
use paseo_core::agents::subagents::{Change, Description, Status};
use paseo_core::timeline::{Item, ToolCall, ToolStatus};
use serde_json::{Value, json};

use super::tools::{self, Tool};
use super::transcript::{self, Message, Transcript, content};
use crate::providers::What;

/// How often the files are read while a helper works.
const PAUSE: Duration = Duration::from_millis(250);
/// How long after a call its helper can still show up.
const LATE: Duration = Duration::from_secs(10);
/// What clients get of one helper. The rest is read only to know when the helper is done.
const MOST_ITEMS: usize = 200;
const MOST_BYTES: usize = 2 * 1024 * 1024;
/// How far helpers of helpers are followed.
const DEEPEST: usize = 8;

/// An agent, by its place in the list of helpers. `None` is the one that the user talks to.
type Agent = Option<usize>;

/// What an agent wrote down.
struct Notes {
    transcript: Transcript,
    /// Tools without a result so far, the oldest first.
    calls: VecDeque<Call>,
    next_step: u64,
    depth: usize,
}

struct Call {
    id: String,
    name: String,
    input: Value,
    /// Clients saw that it runs.
    shown: bool,
}

/// What a helper is for.
#[derive(Clone, Default)]
struct About {
    role: Option<String>,
    kind: Option<String>,
    prompt: Option<String>,
}

struct Helper {
    id: String,
    parent: Agent,
    /// The tool call that started it.
    call: Option<String>,
    about: About,
    cwd: String,
    notes: Notes,
    phase: Phase,
    /// How often it began or finished a turn.
    changes: u32,
    /// How its last turn ended.
    outcome: Option<Status>,
    /// The ids of what clients got, and how much that is.
    items: HashSet<String>,
    bytes: usize,
}

enum Phase {
    Idle,
    Running(Turn),
    Closed,
}

#[derive(Default)]
struct Turn {
    /// When somebody woke the helper for it.
    woken_at: Option<Timestamp>,
    /// It said something, and whether it called tools with that, and how that ended.
    said: Option<(bool, Status)>,
    /// The agent above got its message.
    reported: bool,
}

/// A call of the agent that starts a helper.
struct Invocation {
    about: About,
    status: ToolStatus,
    error: Option<Value>,
    helper: Option<String>,
    ended_at: Option<Instant>,
}

/// Something to do with the files.
enum Job {
    Read,
    /// The helper got a message. `seen` is its [`Helper::changes`] at that time.
    Wake {
        helper: String,
        seen: Option<u32>,
    },
    Close(Vec<String>),
}

pub struct Subagents {
    session: String,
    cwd: String,
    folder: PathBuf,
    root: Notes,
    helpers: Vec<Helper>,
    invocations: IndexMap<String, Invocation>,
    /// Calls that had their effect on helpers.
    handled: HashSet<String>,
    /// An earlier conversation is being repeated.
    repeating: bool,
    jobs: VecDeque<Job>,
    read_at: Option<Instant>,
    closed: bool,
    told: Vec<What>,
}

impl Notes {
    fn new(file: PathBuf, depth: usize) -> Self {
        Self {
            transcript: Transcript::new(file),
            calls: VecDeque::new(),
            next_step: 0,
            depth,
        }
    }

    /// The number of a step. The program leaves it out sometimes.
    fn number(&mut self, step: &Value) -> u64 {
        let number = step["step_index"].as_u64().unwrap_or(self.next_step);
        self.next_step = self.next_step.max(number + 1);
        number
    }
}

impl About {
    fn new(input: &Value) -> Self {
        let [role, kind, prompt] = tools::invoked(input);
        Self { role, kind, prompt }
    }

    /// What this does not say comes from `other`.
    fn or(self, other: Option<&Self>) -> Self {
        let other = other.cloned().unwrap_or_default();
        Self {
            role: self.role.or(other.role),
            kind: self.kind.or(other.kind),
            prompt: self.prompt.or(other.prompt),
        }
    }

    /// How well two descriptions fit together. 0 if they are not about the same helper.
    fn likeness(&self, other: &Self) -> u32 {
        let same = |a: &Option<String>, b: &Option<String>| Some(a.as_ref()? == b.as_ref()?);
        let start = |text: &str| text.chars().take(64).collect::<String>();
        let role = same(&self.role, &other.role);
        let kind = same(&self.kind, &other.kind);
        let prompt = self.prompt.as_ref().zip(other.prompt.as_ref());
        let prompt = prompt.map(|(a, b)| {
            let is_near = a.starts_with(&start(b)) || b.starts_with(&start(a));
            if a == b { 8 } else { 4 * u32::from(is_near) }
        });
        if role == Some(false) || kind == Some(false) || prompt == Some(0) {
            return 0;
        }
        let role = if role.is_some() { 4 } else { 0 };
        let kind = if kind.is_some() { 2 } else { 0 };
        prompt.unwrap_or_default() + role + kind
    }

    fn title(&self) -> Option<&String> {
        self.role.as_ref().or(self.kind.as_ref())
    }

    /// How the call that started the helper looks to people.
    fn detail(&self, helper: &str) -> Value {
        let mut detail = json!({ "type": "sub_agent", "childSessionId": helper, "log": "" });
        if let Some(title) = self.title() {
            detail["subAgentType"] = title.as_str().into();
        }
        if let Some(prompt) = &self.prompt {
            detail["description"] = prompt.as_str().into();
        }
        detail
    }
}

impl Helper {
    fn is_open(&self) -> bool {
        matches!(self.phase, Phase::Idle | Phase::Running(_))
    }

    /// It said its last word in this turn.
    fn is_settled(&self) -> bool {
        let said = match &self.phase {
            Phase::Running(turn) => turn.said,
            _ => None,
        };
        said.is_some_and(|(with_tools, _)| !with_tools) && self.notes.calls.is_empty()
    }

    /// How its turn ends if nothing else comes.
    fn end(&self) -> Status {
        match &self.phase {
            Phase::Running(Turn {
                said: Some((_, status)),
                ..
            }) => *status,
            _ => Status::Completed,
        }
    }
}

impl Subagents {
    /// `repeated` are the calls of an earlier conversation, if the agent goes on with one. `None` if
    /// nobody can know where the program keeps its files.
    pub fn new(
        folder: PathBuf,
        session: &str,
        cwd: &str,
        repeated: Vec<Tool>,
        now: Instant,
    ) -> Option<Self> {
        if !transcript::is_safe(session) {
            return None;
        }
        let mut subagents = Self {
            session: session.into(),
            cwd: cwd.into(),
            root: Notes::new(transcript::file_of(&folder, session), 0),
            folder,
            helpers: vec![],
            invocations: IndexMap::new(),
            handled: HashSet::new(),
            repeating: true,
            jobs: VecDeque::new(),
            read_at: None,
            closed: false,
            told: vec![],
        };
        for tool in &repeated {
            subagents.tool(tool, now);
        }
        subagents.repeated(now);
        Some(subagents)
    }

    /// What happened since the last time.
    pub fn take(&mut self) -> Vec<What> {
        std::mem::take(&mut self.told)
    }

    /// When [`Self::work`] wants to be called.
    pub fn work_at(&self) -> Option<Instant> {
        self.read_at
    }

    /// The agent's tool call, right after clients saw it.
    pub fn tool(&mut self, tool: &Tool, now: Instant) {
        if self.closed {
            return;
        }
        let name = tool.name.as_deref().unwrap_or_default();
        if name == "invoke_subagent" {
            self.invoked(tool, now);
            return;
        }
        // The program can repeat a call that is complete, but it counts only once.
        let is_done = tool.status == "completed";
        if self.repeating || !is_done || self.handled.contains(&tool.id) {
            return;
        }
        let is_clear = match name {
            "send_message" => match tools::recipient(&tool.input) {
                Some(helper) => {
                    self.wake_later(helper);
                    true
                }
                None => false,
            },
            "manage_subagents" => match tools::managed(&tool.input) {
                Some((action, helpers)) => {
                    match action {
                        Some("kill") if !helpers.is_empty() => {
                            let helpers = helpers.into_iter().map(Into::into).collect();
                            self.jobs.push_back(Job::Close(helpers));
                        }
                        // Those that start later stay.
                        Some("kill_all") => {
                            let helpers = self.helpers_of(None).into_iter();
                            let helpers = helpers.map(|at| self.helpers[at].id.clone());
                            self.jobs.push_back(Job::Close(helpers.collect()));
                        }
                        Some("list") => self.jobs.push_back(Job::Read),
                        _ => {}
                    }
                    true
                }
                None => false,
            },
            _ => return,
        };
        if is_clear {
            self.handled.insert(tool.id.clone());
        }
        self.work(now);
    }

    fn invoked(&mut self, tool: &Tool, now: Instant) {
        let before = self.invocations.shift_remove_entry(&tool.id);
        let before = before.map(|(_, before)| before);
        let status = tool.shown_status();
        let ended_at = before.as_ref().and_then(|before| before.ended_at);
        let mut invocation = Invocation {
            about: About::new(&tool.input).or(before.as_ref().map(|before| &before.about)),
            error: (status == ToolStatus::Failed).then(|| tool.error()),
            ended_at: (status != ToolStatus::Running).then(|| ended_at.unwrap_or(now)),
            helper: before.and_then(|before| before.helper),
            status,
        };
        // A call that failed made no helper. The one that looks like it belongs to the next try.
        if invocation.helper.is_none() && status != ToolStatus::Failed {
            let mut found = None;
            for (at, helper) in self.helpers.iter().enumerate() {
                let is_free = helper.call.is_none() && helper.parent.is_none();
                let likeness = invocation.about.likeness(&helper.about);
                let best = found.map_or(0, |(_, best)| best);
                if is_free && likeness > best {
                    found = Some((at, likeness));
                }
            }
            if let Some((at, _)) = found {
                let helper = &mut self.helpers[at];
                helper.call = Some(tool.id.clone());
                invocation.helper = Some(helper.id.clone());
            }
        }
        self.invocations.insert(tool.id.clone(), invocation);
        self.show_invocation(&tool.id);
        self.read_soon(now);
    }

    /// The agent's turn is over.
    pub fn turn_ended(&mut self, status: ToolStatus, now: Instant) {
        if self.closed {
            return;
        }
        let mut ended = vec![];
        for (id, invocation) in &mut self.invocations {
            if invocation.status == ToolStatus::Running {
                invocation.status = status;
                let failed = status == ToolStatus::Failed;
                invocation.error = failed.then(|| json!({ "message": "Turn failed" }));
                invocation.ended_at.get_or_insert(now);
                ended.push(id.clone());
            }
        }
        for id in ended {
            self.show_invocation(&id);
        }
        self.read_soon(now);
    }

    /// Finds the earlier helpers. None of them works any more.
    fn repeated(&mut self, now: Instant) {
        self.read();
        for at in 0..self.helpers.len() {
            if !self.helpers[at].is_open() {
                continue;
            }
            // The program may have ended while a tool ran.
            self.cancel_calls(at);
            let end = self.helpers[at].end();
            self.finish_turn(at, end);
        }
        // Messages between the helpers had their effect long ago.
        self.jobs.clear();
        self.repeating = false;
        self.plan(now);
    }

    pub fn close(&mut self) {
        if !self.closed {
            self.closed = true;
            self.read_at = None;
            self.close_helpers(None);
        }
    }

    fn read_soon(&mut self, now: Instant) {
        if !self.repeating {
            self.jobs.push_back(Job::Read);
            self.work(now);
        }
    }

    fn wake_later(&mut self, helper: &str) {
        if transcript::is_safe(helper) {
            let seen = self.find(helper).map(|at| self.helpers[at].changes);
            self.jobs.push_back(Job::Wake {
                helper: helper.into(),
                seen,
            });
        }
    }

    /// Does what there is to do now.
    pub fn work(&mut self, now: Instant) {
        if self.closed || self.repeating {
            return;
        }
        if self.read_at.take_if(|at| *at <= now).is_some() {
            self.jobs.push_back(Job::Read);
        }
        while let Some(job) = self.jobs.pop_front() {
            match job {
                Job::Read => self.read(),
                Job::Wake { helper, seen } => self.wake(&helper, seen),
                Job::Close(helpers) => {
                    self.read();
                    for helper in helpers {
                        self.close_helper(&helper);
                    }
                }
            }
        }
        self.plan(now);
    }

    /// Reads again soon if a helper works, or should show up.
    fn plan(&mut self, now: Instant) {
        let runs = |helper: &Helper| matches!(helper.phase, Phase::Running(_));
        let is_awaited = |invocation: &Invocation| {
            let may_come = |ended: Instant| now.duration_since(ended) < LATE;
            invocation.helper.is_none() && invocation.ended_at.is_none_or(may_come)
        };
        if self.helpers.iter().any(runs) || self.invocations.values().any(is_awaited) {
            self.read_at.get_or_insert(now + PAUSE);
        } else {
            self.read_at = None;
        }
    }

    fn wake(&mut self, id: &str, seen: Option<u32>) {
        let before = self.find(id).map_or(0, |at| self.helpers[at].changes);
        self.read();
        let Some(at) = self.find(id) else {
            return;
        };
        let helper = &self.helpers[at];
        // It may have answered already, and nothing would end another turn.
        let is_same = helper.changes == seen.unwrap_or(before);
        if matches!(helper.phase, Phase::Idle) && is_same {
            self.start_turn(at, None);
        }
        self.read();
    }

    /// Reads what the agent and its open helpers wrote, until there is nothing more.
    fn read(&mut self) {
        loop {
            let open = |(at, helper): (usize, &Helper)| helper.is_open().then_some(Some(at));
            let helpers = self.helpers.iter().enumerate().filter_map(open);
            let agents: Vec<Agent> = [None].into_iter().chain(helpers).collect();
            let mut heard = false;
            for agent in agents {
                // One can end another.
                if !self.is_open(agent) {
                    continue;
                }
                let steps = self.notes(agent).transcript.steps();
                heard |= !steps.is_empty();
                for step in steps {
                    if self.is_open(agent) {
                        self.step(agent, &step);
                    }
                }
            }
            if !heard {
                break;
            }
        }
        for at in 0..self.helpers.len() {
            let helper = &self.helpers[at];
            let reported = matches!(&helper.phase, Phase::Running(turn) if turn.reported);
            if reported && helper.is_settled() {
                self.finish_turn(at, Status::Completed);
            }
        }
    }

    /// Reads what one helper wrote. `idle_at` is when it was done, if that is why. Then this tells
    /// whether it got another message after that.
    fn read_helper(&mut self, at: usize, idle_at: Option<Timestamp>) -> bool {
        let mut woken = false;
        while self.helpers[at].is_open() {
            let steps = self.helpers[at].notes.transcript.steps();
            if steps.is_empty() {
                break;
            }
            for step in steps {
                if !self.helpers[at].is_open() {
                    break;
                }
                let message = transcript::message(&step).filter(|told| told.sender != "system");
                let told_at = message.and_then(|message| message.at);
                if !woken && idle_at.zip(told_at).is_some_and(|(idle, told)| idle < told) {
                    let end = self.helpers[at].end();
                    self.finish_turn(at, end);
                    woken = true;
                }
                self.step(Some(at), &step);
            }
        }
        woken
    }

    fn read_with_theirs(&mut self, at: usize) {
        self.read_helper(at, None);
        for at in self.helpers_of(Some(at)) {
            self.read_with_theirs(at);
        }
    }

    fn notes(&mut self, agent: Agent) -> &mut Notes {
        match agent {
            Some(at) => &mut self.helpers[at].notes,
            None => &mut self.root,
        }
    }

    fn find(&self, id: &str) -> Agent {
        self.helpers.iter().position(|helper| helper.id == id)
    }

    fn helpers_of(&self, agent: Agent) -> Vec<usize> {
        let helpers = self.helpers.iter().enumerate();
        let own = helpers.filter(|(_, helper)| helper.parent == agent);
        own.map(|(at, _)| at).collect()
    }

    fn is_open(&self, agent: Agent) -> bool {
        agent.is_none_or(|at| self.helpers[at].is_open())
    }

    /// Takes in what an agent wrote down.
    fn step(&mut self, agent: Agent, step: &Value) {
        let number = self.notes(agent).number(step);
        let at = step["created_at"].as_str();
        match step["type"].as_str().unwrap_or_default() {
            "USER_INPUT" => {
                if let Some(helper) = agent {
                    self.show_prompt(helper, number, transcript::asked(step), at);
                }
            }
            "SYSTEM_MESSAGE" => {
                if let Some(message) = transcript::message(step) {
                    self.message(agent, number, &message, at);
                }
            }
            "ERROR_MESSAGE" => {
                if let Some(helper) = agent {
                    let own = step["error"].as_str().unwrap_or_default().trim();
                    let texts = [own, content(step).trim(), "Subagent error"];
                    let message = texts.into_iter().find(|text| !text.is_empty());
                    let message = message.unwrap_or_default().into();
                    self.show(helper, format!("err:{number}"), Item::Error { message }, at);
                }
            }
            "PLANNER_RESPONSE" => self.response(agent, number, step),
            "GENERIC" => self.result(agent, step),
            _ => {}
        }
    }

    fn show_prompt(&mut self, helper: usize, number: u64, text: &str, at: Option<&str>) {
        if text.is_empty() {
            return;
        }
        let id = format!("user:{number}");
        let item = Item::UserMessage {
            text: text.into(),
            message_id: Some(format!("{}:{id}", self.helpers[helper].id)),
            client_message_id: None,
            images: vec![],
        };
        self.show(helper, id, item, at);
    }

    /// An agent got a message.
    fn message(&mut self, agent: Agent, number: u64, message: &Message, at: Option<&str>) {
        // Another agent could write the same words.
        if let Some(helper) = transcript::idle(message) {
            self.settle(helper, message.at);
            return;
        }
        if message.sender == "system" {
            return;
        }
        let sender = self.find(message.sender);
        if let Some(sender) = sender.filter(|at| self.helpers[*at].parent == agent)
            && self.helpers[sender].is_open()
        {
            if let Phase::Running(turn) = &mut self.helpers[sender].phase {
                turn.reported = true;
            }
            self.read_helper(sender, None);
            if self.helpers[sender].is_settled() {
                self.finish_turn(sender, Status::Completed);
            }
            if let Some(woken) = agent {
                self.start_turn(woken, message.at);
            }
            return;
        }
        let Some(helper) = agent.filter(|at| self.is_above(*at, message.sender)) else {
            return;
        };
        match &mut self.helpers[helper].phase {
            Phase::Running(turn) => turn.woken_at = message.at.or(turn.woken_at),
            _ => self.start_turn(helper, message.at),
        }
        self.show_prompt(helper, number, message.body, at);
    }

    fn is_above(&self, helper: usize, sender: &str) -> bool {
        let mut parent = self.helpers[helper].parent;
        while let Some(at) = parent {
            if self.helpers[at].id == sender {
                return true;
            }
            parent = self.helpers[at].parent;
        }
        sender == self.session
    }

    /// A helper has nothing more to do since `idle_at`.
    fn settle(&mut self, id: &str, idle_at: Option<Timestamp>) {
        let Some(at) = self.find(id) else {
            return;
        };
        if self.read_helper(at, idle_at) {
            return;
        }
        let helper = &self.helpers[at];
        let Phase::Running(turn) = &helper.phase else {
            return;
        };
        let was_before = idle_at.zip(turn.woken_at);
        let was_before = was_before.is_some_and(|(idle, woken)| idle < woken);
        if !was_before && helper.notes.calls.is_empty() {
            let end = helper.end();
            self.finish_turn(at, end);
        }
    }

    /// An agent thought, spoke or called tools.
    fn response(&mut self, agent: Agent, number: u64, step: &Value) {
        let made_at = step["created_at"].as_str();
        // Whatever it called before is over, also without a result.
        let before = std::mem::take(&mut self.notes(agent).calls);
        for call in before.iter().filter(|call| call.shown) {
            if let Some(helper) = agent {
                let detail = tools::written_down(&call.name, &call.input, None);
                self.show_call(helper, call, (ToolStatus::Completed, None), detail, made_at);
            }
        }
        let calls = transcript::calls(step);
        let has_calls = !calls.is_empty();
        let status = match step["status"].as_str() {
            Some("CANCELED") => Status::Canceled,
            Some("ERROR") => Status::Failed,
            _ => Status::Completed,
        };
        if let Some(at) = agent
            && let Phase::Running(turn) = &mut self.helpers[at].phase
        {
            turn.said = Some((has_calls, status));
        }
        let thought = step["thinking"].as_str().unwrap_or_default().trim();
        if let Some(helper) = agent.filter(|_| !thought.is_empty()) {
            let text = thought.into();
            self.show(
                helper,
                format!("reason:{number}"),
                Item::Reasoning { text },
                made_at,
            );
        }
        for (index, (name, input)) in calls.into_iter().enumerate() {
            let owner = agent.map_or(&self.session, |at| &self.helpers[at].id);
            let mut call = Call {
                id: format!("{owner}:call:{number}:{index}"),
                name,
                input,
                shown: false,
            };
            if let Some(helper) = agent.filter(|_| call.plan().is_none()) {
                let detail = tools::written_down(&call.name, &call.input, None);
                let running = (ToolStatus::Running, None);
                call.shown = self.show_call(helper, &call, running, detail, made_at);
            }
            self.notes(agent).calls.push_back(call);
        }
        let Some(helper) = agent else {
            return;
        };
        let text = content(step);
        if !text.trim().is_empty() {
            let id = format!("msg:{number}");
            let item = Item::AssistantMessage {
                text: text.into(),
                message_id: Some(format!("{}:{id}", self.helpers[helper].id)),
            };
            self.show(helper, id, item, made_at);
        }
        if !has_calls && status != Status::Completed {
            self.finish_turn(helper, status);
        }
    }

    /// An agent got the result of the tool that it called first.
    fn result(&mut self, agent: Agent, step: &Value) {
        let made_at = step["created_at"].as_str();
        let output = transcript::output(step);
        let status = match step["status"].as_str() {
            Some("ERROR") => ToolStatus::Failed,
            Some("CANCELED") => ToolStatus::Canceled,
            _ => ToolStatus::Completed,
        };
        let Some(call) = self.notes(agent).calls.pop_front() else {
            return;
        };
        if call.name == "invoke_subagent"
            && let Some(made) = transcript::made(output)
        {
            let id = made.conversation_id.clone();
            if !self.found(agent, &call, made, made_at)
                && let Some(helper) = agent
            {
                let text = format!("Subagent {id} was not expanded");
                let detail = json!({ "type": "plain_text", "label": call.name, "text": text });
                self.show_call(
                    helper,
                    &call,
                    (ToolStatus::Completed, None),
                    detail,
                    made_at,
                );
            }
            return;
        }
        if status == ToolStatus::Completed && call.name == "manage_subagents" {
            self.manage(agent, &call.input, output, transcript::done_at(step));
        }
        let Some(helper) = agent else {
            return;
        };
        if status == ToolStatus::Completed {
            if call.name == "send_message"
                && let Some(recipient) = tools::recipient(&call.input)
            {
                self.wake_later(recipient);
            }
            if let Some(plan) = call.plan() {
                self.show_whole(helper, "acp-plan", plan, made_at);
                return;
            }
        }
        let text = Some(output).filter(|text| !text.trim().is_empty());
        let error = (status == ToolStatus::Failed).then(|| {
            let own = step["error"].as_str().map(str::trim);
            let own = own.filter(|error| !error.is_empty());
            own.or(text).unwrap_or("Tool failed").into()
        });
        let detail = tools::written_down(&call.name, &call.input, text);
        self.show_call(helper, &call, (status, error), detail, made_at);
    }

    /// An agent asked about its helpers, or ended some.
    fn manage(&mut self, agent: Agent, input: &Value, output: &str, at: Option<Timestamp>) {
        let Some((action, ids)) = tools::managed(input) else {
            return;
        };
        match action {
            Some("kill") => {
                for id in ids {
                    if let Some(at) = self.find(id) {
                        self.read_with_theirs(at);
                    }
                    self.close_helper(id);
                }
            }
            Some("kill_all") => {
                for at in self.helpers_of(agent) {
                    self.read_with_theirs(at);
                }
                self.close_helpers(agent);
            }
            Some("list") => {
                for id in transcript::idle_ones(output) {
                    self.settle(&id, at);
                }
            }
            _ => {}
        }
    }

    /// An agent started a helper. `false` if it is not followed.
    fn found(
        &mut self,
        parent: Agent,
        call: &Call,
        made: transcript::Made,
        at: Option<&str>,
    ) -> bool {
        let id = made.conversation_id;
        let depth = self.notes(parent).depth;
        let is_closed = parent.is_some_and(|at| matches!(self.helpers[at].phase, Phase::Closed));
        if id == self.session || self.find(&id).is_some() || depth >= DEEPEST || is_closed {
            return false;
        }
        let about = About::new(&call.input);
        let invocation = match parent {
            None => self.claim(&about, &id),
            Some(_) => None,
        };
        let known = invocation.as_ref().map(|id| &self.invocations[id].about);
        let own_file = made.log_absolute_uri.as_deref().and_then(transcript::local);
        let own_file = own_file.filter(|file| file.ends_with("transcript.jsonl"));
        let file = own_file.unwrap_or_else(|| transcript::file_of(&self.folder, &id));
        let folders = made.workspace_uris.unwrap_or_default();
        let cwd = folders.first().and_then(|folder| transcript::local(folder));
        let cwd = cwd.map(|cwd| cwd.to_string_lossy().into_owned());
        let above = parent.map_or(&self.cwd, |at| &self.helpers[at].cwd);
        let new = self.helpers.len();
        self.helpers.push(Helper {
            about: about.or(known),
            call: match parent {
                None => invocation.clone(),
                Some(_) => Some(call.id.clone()),
            },
            cwd: cwd.unwrap_or_else(|| above.clone()),
            notes: Notes::new(file, depth + 1),
            id,
            parent,
            phase: Phase::Idle,
            changes: 0,
            outcome: None,
            items: HashSet::new(),
            bytes: 0,
        });
        let helper = &self.helpers[new];
        self.describe(Description {
            id: helper.id.clone(),
            title: Some(helper.about.title().cloned()),
            description: Some(helper.about.prompt.clone()),
            status: Some(Status::Running),
            tool_call_id: Some(helper.call.clone()),
            cwd: Some(Some(helper.cwd.clone())),
            parent_subagent_id: Some(parent.map(|at| self.helpers[at].id.clone())),
            ..Description::default()
        });
        self.start_turn(new, None);
        if let Some(invocation) = invocation {
            self.show_invocation(&invocation);
        } else if let Some(parent) = parent {
            let helper = &self.helpers[new];
            let detail = helper.about.detail(&helper.id);
            self.show_call(parent, call, (ToolStatus::Completed, None), detail, at);
        }
        true
    }

    /// Finds the agent's call that a helper belongs to.
    fn claim(&mut self, about: &About, helper: &str) -> Option<String> {
        let mut found = None;
        for (id, invocation) in &mut self.invocations {
            let failed = matches!(invocation.status, ToolStatus::Failed | ToolStatus::Canceled);
            let likeness = invocation.about.likeness(about);
            let best = found.as_ref().map_or(0, |(_, _, best)| *best);
            if invocation.helper.is_none() && !failed && likeness > best {
                found = Some((id, invocation, likeness));
            }
        }
        let (id, invocation, _) = found?;
        invocation.helper = Some(helper.into());
        Some(id.clone())
    }

    fn describe(&mut self, description: Description) {
        let change = Change::Described(Box::new(description));
        self.told.push(What::Subagent(change));
    }

    fn tell_status(&mut self, at: usize, status: Status) {
        self.describe(Description {
            id: self.helpers[at].id.clone(),
            status: Some(status),
            ..Description::default()
        });
    }

    /// Does nothing if the helper works already.
    fn start_turn(&mut self, at: usize, woken_at: Option<Timestamp>) {
        let helper = &mut self.helpers[at];
        if matches!(helper.phase, Phase::Idle) {
            helper.changes += 1;
            helper.outcome = None;
            helper.phase = Phase::Running(Turn {
                woken_at,
                ..Turn::default()
            });
            self.tell_status(at, Status::Running);
        }
    }

    fn finish_turn(&mut self, at: usize, status: Status) {
        let helper = &mut self.helpers[at];
        if matches!(helper.phase, Phase::Running(_)) {
            helper.changes += 1;
            helper.outcome = Some(status);
            helper.phase = Phase::Idle;
            self.tell_status(at, status);
        }
    }

    fn close_helper(&mut self, id: &str) {
        if let Some(at) = self.find(id) {
            self.close_with_theirs(at);
        }
    }

    fn close_helpers(&mut self, agent: Agent) {
        for at in self.helpers_of(agent) {
            self.close_with_theirs(at);
        }
    }

    fn close_with_theirs(&mut self, at: usize) {
        if matches!(self.helpers[at].phase, Phase::Closed) {
            return;
        }
        self.close_helpers(Some(at));
        if self.helpers[at].is_open() {
            self.finish_turn(at, Status::Canceled);
            self.cancel_calls(at);
            let outcome = self.helpers[at].outcome;
            self.tell_status(at, outcome.unwrap_or(Status::Completed));
        }
        self.helpers[at].notes.calls.clear();
        self.helpers[at].phase = Phase::Closed;
    }

    /// Nobody will tell how the helper's tools end.
    fn cancel_calls(&mut self, at: usize) {
        for call in std::mem::take(&mut self.helpers[at].notes.calls) {
            if call.shown {
                let detail = tools::written_down(&call.name, &call.input, None);
                self.show_call(at, &call, (ToolStatus::Canceled, None), detail, None);
            }
        }
    }

    /// Shows the agent's call as what it is: the start of a helper.
    fn show_invocation(&mut self, id: &str) {
        let invocation = &self.invocations[id];
        let Some(helper) = &invocation.helper else {
            return;
        };
        let Some(at) = self.find(helper) else {
            return;
        };
        let helper = &self.helpers[at];
        let about = helper.about.clone().or(Some(&invocation.about));
        let row = ToolCall {
            agent_message: None,
            call_id: id.into(),
            name: "invoke_subagent".into(),
            mcp: None,
            status: invocation.status,
            error: invocation.error.clone(),
            detail: about.detail(&helper.id),
            metadata: None,
        };
        self.told.push(What::Item(row.into()));
    }

    fn show_call(
        &mut self,
        helper: usize,
        call: &Call,
        (status, error): (ToolStatus, Option<Value>),
        detail: Value,
        at: Option<&str>,
    ) -> bool {
        let row = ToolCall {
            agent_message: None,
            call_id: call.id.clone(),
            name: call.name.clone(),
            mcp: None,
            status,
            error,
            detail,
            metadata: None,
        };
        self.show_whole(helper, &call.id, row.into(), at)
    }

    fn show(&mut self, helper: usize, id: String, item: Item, at: Option<&str>) {
        let id = format!("{}:{id}", self.helpers[helper].id);
        self.show_whole(helper, &id, item, at);
    }

    /// `false` if clients do not get it, because it is too much.
    fn show_whole(&mut self, at: usize, id: &str, mut item: Item, when: Option<&str>) -> bool {
        let helper = &mut self.helpers[at];
        if !helper.is_open() {
            return false;
        }
        let is_known = helper.items.contains(id);
        if !is_known && helper.items.len() >= MOST_ITEMS {
            return false;
        }
        let size = |item: &Item| serde_json::to_string(item).map_or(0, |text| text.len());
        if helper.bytes + size(&item) > MOST_BYTES {
            // Clients still have to know that a tool is done.
            let Item::ToolCall(call) = &mut item else {
                return false;
            };
            if !is_known || call.status == ToolStatus::Running {
                return false;
            }
            call.detail =
                json!({ "type": "plain_text", "label": call.name, "text": "Output omitted" });
            let error = json!({ "message": "Tool output omitted" });
            call.error = call.error.take().map(|_| error);
        }
        helper.items.insert(id.into());
        helper.bytes += size(&item);
        self.told.push(What::Subagent(Change::Item {
            id: helper.id.clone(),
            item,
            at: when.map(Into::into),
        }));
        true
    }
}

impl Call {
    /// The plan that it tells, if it is no tool for people.
    fn plan(&self) -> Option<Item> {
        let is_plan = self.name == tools::STEPS;
        let items = is_plan.then(|| tools::steps(&self.input)).flatten()?;
        Some(Item::Todo { items })
    }
}

#[cfg(test)]
mod tests;
