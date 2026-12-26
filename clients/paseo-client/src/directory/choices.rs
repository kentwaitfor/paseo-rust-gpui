//! What the user chooses for an agent, such as another model.
//!
//! A choice shows at once. The daemon gets the choices for one agent after each other. One that waits
//! gives way to a later one of its kind, so that somebody who goes through all modes quickly does
//! not start each of them. If the daemon refuses, the agent shows what it had. If it agrees, the
//! choice shows until the agent itself says the same, or for a second.

use std::borrow::Cow;
use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::{
    AgentConfigApply, AgentConfigApplyRequestMessage, AgentSnapshotPayload, SessionOutboundMessage,
    SetAgentModeRequestMessage, SetAgentModeResponseMessagePayload,
    SetAgentModeResponseMessagePayloadNotice as WireNotice, SetAgentModelRequestMessage,
    SetAgentThinkingRequestMessage,
};
use serde_json::Value;

use super::Agents;
use crate::connection::{Connection, QuestionId};
use crate::questions::{Ask, Failure, Question};
use crate::time::Moment;

/// How long a choice shows after the daemon agreed, if the agent does not say so itself.
const FOLLOWS_WITHIN: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Model(String),
    Mode(String),
    Thinking(String),
    /// An option of the provider. Null takes it back.
    Option(String, Value),
    /// All of these at once, each of another kind.
    Several(Vec<Self>),
}

/// Something that the provider has to say about a choice that it took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub tone: Tone,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Warning,
    Error,
}

/// Told what came of a choice. One that gave way to a later one also went well.
pub type Done = Box<dyn FnOnce(Result<Option<Notice>, Failure>) + Send>;

impl Choice {
    fn is_same_kind(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Option(one, _), Self::Option(other, _)) => one == other,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }

    /// Another model can have other modes and levels, so what comes after it can't come before it.
    fn is_barrier(&self) -> bool {
        matches!(self, Self::Model(_) | Self::Several(_))
    }

    /// What shows by itself, and ends by itself.
    fn parts(&self) -> &[Self] {
        match self {
            Self::Several(parts) => parts,
            one => std::slice::from_ref(one),
        }
    }

    fn apply(&self, agent: &mut AgentSnapshotPayload) {
        let runs = agent.runtime_info.as_mut();
        match self {
            Self::Model(id) => {
                agent.model = Some(id.clone());
                if let Some(runs) = runs {
                    runs.model = Some(Some(id.clone()));
                }
            }
            Self::Mode(id) => {
                agent.current_mode_id = Some(id.clone());
                if let Some(runs) = runs {
                    runs.mode_id = Some(Some(id.clone()));
                }
            }
            Self::Thinking(id) => {
                agent.thinking_option_id = Some(Some(id.clone()));
                if let Some(runs) = runs {
                    runs.thinking_option_id = Some(Some(id.clone()));
                }
            }
            Self::Option(key, Value::Null) => {
                if let Some(options) = &mut agent.options {
                    options.shift_remove(key);
                }
            }
            Self::Option(key, value) => {
                let options = agent.options.get_or_insert_default();
                options.insert(key.clone(), value.clone());
            }
            Self::Several(parts) => {
                for part in parts {
                    part.apply(agent);
                }
            }
        }
    }

    /// Whether the agent says so itself. `model` is the one that it had before the choice.
    fn is_said_by(&self, agent: &AgentSnapshotPayload, model: Option<&str>) -> bool {
        let runs = agent.runtime_info.as_ref();
        match self {
            // The provider may give the model another name than the one that was chosen.
            Self::Model(id) => {
                agent.model.as_ref() == Some(id)
                    || running_model(agent) == Some(id)
                    || running_model(agent) != model
            }
            Self::Mode(id) => {
                let running = runs.and_then(|runs| runs.mode_id.as_ref()?.as_ref());
                agent.current_mode_id.as_ref() == Some(id) || running == Some(id)
            }
            Self::Thinking(id) => {
                let chosen = agent.thinking_option_id.as_ref().and_then(Option::as_ref);
                let running = runs.and_then(|runs| runs.thinking_option_id.as_ref()?.as_ref());
                if id == "default" {
                    return running.or(chosen).is_none_or(|level| level == "default");
                }
                chosen == Some(id) || running == Some(id)
            }
            Self::Option(key, value) => {
                let said = agent.options.as_ref().and_then(|options| options.get(key));
                said.unwrap_or(&Value::Null) == value
            }
            Self::Several(parts) => parts.iter().all(|part| part.is_said_by(agent, model)),
        }
    }

    fn question(&self, agent: &str, provider: Option<String>) -> Question {
        let (agent_id, request_id) = (agent.to_owned(), String::new());
        match self {
            Self::Model(id) => SetAgentModelRequestMessage {
                r#type: Default::default(),
                agent_id,
                model_id: Some(id.clone()),
                expected_provider: provider,
                request_id,
            }
            .into(),
            Self::Mode(id) => SetAgentModeRequestMessage {
                r#type: Default::default(),
                agent_id,
                mode_id: id.clone(),
                expected_provider: provider,
                request_id,
            }
            .into(),
            Self::Thinking(id) => SetAgentThinkingRequestMessage {
                r#type: Default::default(),
                agent_id,
                thinking_option_id: Some(id.clone()),
                expected_provider: provider,
                request_id,
            }
            .into(),
            Self::Option(..) | Self::Several(_) => AgentConfigApplyRequestMessage {
                r#type: Default::default(),
                agent_id,
                config: self.config(),
                expected_provider: provider,
                request_id,
            }
            .into(),
        }
    }

    fn config(&self) -> AgentConfigApply {
        let mut config = AgentConfigApply {
            model_id: None,
            mode_id: None,
            thinking_option_id: None,
            feature_values: None,
            options: None,
        };
        for part in self.parts() {
            match part {
                Self::Model(id) => config.model_id = Some(Some(id.clone())),
                Self::Mode(id) => config.mode_id = Some(id.clone()),
                Self::Thinking(id) => config.thinking_option_id = Some(Some(id.clone())),
                Self::Option(key, value) => {
                    let options = config.options.get_or_insert_default();
                    options.insert(key.clone(), value.clone());
                }
                Self::Several(_) => {}
            }
        }
        config
    }

    /// The name of the request, for a refusal that does not say why.
    fn request(&self) -> &'static str {
        match self {
            Self::Model(_) => SetAgentModelRequestMessage::NAME,
            Self::Mode(_) => SetAgentModeRequestMessage::NAME,
            Self::Thinking(_) => SetAgentThinkingRequestMessage::NAME,
            Self::Option(..) | Self::Several(_) => AgentConfigApplyRequestMessage::NAME,
        }
    }
}

fn running_model(agent: &AgentSnapshotPayload) -> Option<&str> {
    let runs = agent.runtime_info.as_ref();
    let running = runs.and_then(|runs| runs.model.as_ref()?.as_deref());
    running.or(agent.model.as_deref())
}

/// What the user chose for the agents that do not say it themselves yet. Copies cost little.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chosen(Arc<BTreeMap<String, Vec<Choice>>>);

impl Chosen {
    /// The agent as the user wants it.
    pub fn of<'a>(&self, agent: &'a AgentSnapshotPayload) -> Cow<'a, AgentSnapshotPayload> {
        let Some(choices) = self.0.get(&agent.id) else {
            return Cow::Borrowed(agent);
        };
        let mut agent = agent.clone();
        for choice in choices {
            choice.apply(&mut agent);
        }
        Cow::Owned(agent)
    }
}

/// Tells choices apart that are of the same kind.
type Number = u64;

struct Shows {
    number: Number,
    choice: Choice,
    /// What the agent had before.
    model: Option<String>,
    /// The daemon agreed. It shows no longer than this.
    until: Option<Duration>,
}

struct Waiting {
    number: Number,
    choice: Choice,
    done: Done,
}

struct Line {
    /// If the agent goes on with another one, nothing of this counts any more.
    provider: String,
    /// In the order in which they were chosen.
    shows: Vec<Shows>,
    waiting: VecDeque<Waiting>,
    asked: Option<(QuestionId, Waiting)>,
}

impl Line {
    fn end(self) {
        let asked = self.asked.map(|(_, asked)| asked);
        for waiting in self.waiting.into_iter().chain(asked) {
            (waiting.done)(Ok(None));
        }
    }

    /// A choice waits for all before it, or takes the place of one that waits.
    fn queue(&mut self, new: Waiting) {
        let mut before = self.waiting.iter_mut().rev();
        let last =
            before.find(|old| old.choice.is_barrier() || old.choice.is_same_kind(&new.choice));
        match last {
            Some(old) if !old.choice.is_barrier() => {
                let old = std::mem::replace(old, new);
                (old.done)(Ok(None));
            }
            _ => self.waiting.push_back(new),
        }
    }
}

/// The choices on their way.
#[derive(Default)]
pub(super) struct Choices {
    lines: BTreeMap<String, Line>,
    last: Number,
}

impl fmt::Debug for Choices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.lines.keys()).finish()
    }
}

/// The agent, unless it is gone or archived.
fn living<'a>(agents: &'a Agents, id: &str) -> Option<&'a AgentSnapshotPayload> {
    let said = &agents.get(id)?.said;
    said.archived_at
        .iter()
        .flatten()
        .next()
        .is_none()
        .then_some(said)
}

impl Choices {
    pub(super) fn wanted(&self) -> Chosen {
        let lines = self.lines.iter().filter(|(_, line)| !line.shows.is_empty());
        let all = lines.map(|(agent, line)| {
            let choices = line.shows.iter().map(|shows| shows.choice.clone());
            (agent.clone(), choices.collect())
        });
        Chosen(Arc::new(all.collect()))
    }

    pub(super) fn choose(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        agents: &Agents,
        agent: &str,
        choice: Choice,
        done: Done,
    ) {
        let Some(said) = living(agents, agent) else {
            return done(Ok(None));
        };
        self.last += 1;
        let number = self.last;
        let line = self.lines.entry(agent.to_owned()).or_insert_with(|| Line {
            provider: said.provider.clone(),
            shows: vec![],
            waiting: VecDeque::new(),
            asked: None,
        });
        for part in choice.parts() {
            line.shows.retain(|old| !old.choice.is_same_kind(part));
            line.shows.push(Shows {
                number,
                choice: part.clone(),
                model: running_model(said).map(Into::into),
                until: None,
            });
        }
        line.queue(Waiting {
            number,
            choice,
            done,
        });
        ask_next(now, connection, agent, line);
    }

    pub(super) fn is_asked(&self, question: QuestionId) -> bool {
        self.line_of(question).is_some()
    }

    fn line_of(&self, question: QuestionId) -> Option<String> {
        let asked = |line: &Line| line.asked.as_ref().is_some_and(|(id, _)| *id == question);
        let found = self.lines.iter().find(|(_, line)| asked(line));
        found.map(|(agent, _)| agent.clone())
    }

    pub(super) fn answered(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        question: QuestionId,
        answer: Result<Arc<SessionOutboundMessage>, Failure>,
    ) {
        let Some(agent) = self.line_of(question) else {
            return;
        };
        let Some(line) = self.lines.get_mut(&agent) else {
            return;
        };
        let Some((_, asked)) = line.asked.take() else {
            return;
        };
        let answer = answer.and_then(|answer| taken(&asked.choice, &answer));
        let own = |one: &Shows| one.number == asked.number;
        // Otherwise something else was chosen since, so nobody cares any more.
        let counts = asked.choice.parts().is_empty() || line.shows.iter().any(own);
        match answer {
            Ok(_) => {
                for one in line.shows.iter_mut().filter(|one| own(one)) {
                    one.until = Some(now.steady + FOLLOWS_WITHIN);
                }
            }
            Err(_) => line.shows.retain(|one| !own(one)),
        }
        let result = if counts { answer } else { Ok(None) };
        (asked.done)(result);
        ask_next(now, connection, &agent, line);
    }

    /// Lets go of what the agents say themselves by now, and of all for agents that are gone.
    /// Whether that changed anything.
    pub(super) fn follow(&mut self, agents: &Agents) -> bool {
        let is_gone = |agent: &str, line: &Line| {
            living(agents, agent).is_none_or(|said| said.provider != line.provider)
        };
        let gone: Vec<_> = self
            .lines
            .extract_if(.., |agent, line| is_gone(agent, line))
            .collect();
        let mut has_changed = !gone.is_empty();
        for (_, line) in gone {
            line.end();
        }
        for (agent, line) in &mut self.lines {
            let Some(said) = living(agents, agent) else {
                continue;
            };
            let before = line.shows.len();
            line.shows.retain(|one| {
                one.until.is_none() || !one.choice.is_said_by(said, one.model.as_deref())
            });
            has_changed |= line.shows.len() < before;
        }
        self.sweep();
        has_changed
    }

    pub(super) fn wake_at(&self) -> Option<Duration> {
        let shows = self.lines.values().flat_map(|line| &line.shows);
        shows.filter_map(|one| one.until).min()
    }

    /// Whether anything ended.
    pub(super) fn tick(&mut self, now: Moment) -> bool {
        let mut has_changed = false;
        for line in self.lines.values_mut() {
            let before = line.shows.len();
            line.shows
                .retain(|one| one.until.is_none_or(|until| until > now.steady));
            has_changed |= line.shows.len() < before;
        }
        self.sweep();
        has_changed
    }

    fn sweep(&mut self) {
        self.lines.retain(|_, line| {
            !line.shows.is_empty() || !line.waiting.is_empty() || line.asked.is_some()
        });
    }
}

fn ask_next(now: Moment, connection: &mut Connection, agent: &str, line: &mut Line) {
    if line.asked.is_some() {
        return;
    }
    let Some(next) = line.waiting.pop_front() else {
        return;
    };
    let switches = connection
        .server()
        .is_some_and(|server| server.can("providerSwitching"));
    let provider = switches.then(|| line.provider.clone());
    let question = next.choice.question(agent, provider);
    line.asked = Some((connection.ask(now, question), next));
}

/// What the daemon says to a choice.
fn taken(choice: &Choice, answer: &SessionOutboundMessage) -> Result<Option<Notice>, Failure> {
    let said: &SetAgentModeResponseMessagePayload = match answer {
        SessionOutboundMessage::SetAgentModeResponse(answer) => &answer.payload,
        SessionOutboundMessage::SetAgentModelResponse(answer) => &answer.payload,
        SessionOutboundMessage::SetAgentThinkingResponse(answer) => &answer.payload,
        SessionOutboundMessage::AgentConfigApplyResponse(answer) => &answer.payload,
        _ => return Err(Failure::Broken(choice.request().into())),
    };
    if !said.accepted {
        let method = match choice {
            Choice::Model(_) => "setAgentModel",
            Choice::Mode(_) => "setAgentMode",
            Choice::Thinking(_) => "setAgentThinkingOption",
            Choice::Option(..) | Choice::Several(_) => "applyAgentConfig",
        };
        let error = said.error.clone();
        return Err(Failure::Refused {
            error: error.unwrap_or_else(|| format!("{method} rejected")),
            code: None,
            request: Some(choice.request().into()),
            in_answer: true,
        });
    }
    let notice = said.notice.as_ref().and_then(Option::as_ref);
    Ok(notice
        .map(|notice| match notice {
            WireNotice::Info(notice) => (Tone::Info, &notice.message),
            WireNotice::Warning(notice) => (Tone::Warning, &notice.message),
            WireNotice::Error(notice) => (Tone::Error, &notice.message),
        })
        .map(|(tone, text)| Notice {
            tone,
            text: text.clone(),
        }))
}
