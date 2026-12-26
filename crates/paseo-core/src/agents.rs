//! Agents: what one is, and how it moves between waiting, working and done.

mod background;
pub mod caller;
mod catalog;
mod change;
pub mod creating;
mod family;
pub mod following;
mod helpers;
pub mod idling;
pub mod letters;
pub mod mailbox;
mod names;
pub mod news;
pub mod notices;
mod permissions;
mod prompt;
mod reported;
mod settings;
mod standing;
pub mod subagents;
mod switching;
mod tool_policy;
mod tool_servers;
mod visibility;

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::timeline::Metric;

pub use background::{Errands, Going, Heartbeat, Watch, Work, is_the_daemons};
pub use catalog::{About, Catalog, Command, CommandKind, Earlier, Model, OwnModel, Thinking};
pub use change::{Change, patch};
pub use family::parent_in;
pub use helpers::{Helper, Hint, Offer, helpers};
pub use names::{NoAgent, is_full_id, named};
pub use permissions::{Action, Answer, Request, RequestKind};
pub use prompt::{Block, Picture, Prompt, written};
pub use settings::{Choice, Setting};
pub use standing::Standing;
pub use switching::{Former, Target};
pub use tool_policy::{ToolPolicy, ToolRef, Unmatched};
pub use tool_servers::{RemoteServer, ToolServer, ToolServers};
pub use visibility::{Reach, Visibility};

/// What the user chose when creating the agent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub model: Option<String>,
    pub mode: Option<String>,
    pub thinking: Option<String>,
    /// Settings that only the provider understands.
    pub provider_options: Option<Map<String, Value>>,
    /// Instructions for this agent only. They come before those for every agent.
    pub instructions: Option<String>,
    pub tool_servers: Option<ToolServers>,
    pub tool_policy: Option<ToolPolicy>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Initializing,
    Idle,
    Running,
    Error,
    Closed,
}

/// Why the agent asks to be looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    Finished,
    Error,
    Permission,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attention {
    pub reason: Reason,
    pub since: String,
}

/// A way of working that the provider offers, such as asking before each change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color_tier: Option<String>,
    pub permission_tier: Option<String>,
    /// Whether the agent never asks, so that nobody has to watch it. `None` if the provider does not
    /// say, which counts as no. Clients see the difference.
    pub unattended: Option<bool>,
}

impl Mode {
    pub fn is_unattended(&self) -> bool {
        self.unattended == Some(true)
    }
}

/// What a provider can do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub streaming: bool,
    pub saved_sessions: bool,
    pub session_list: bool,
    pub changing_modes: bool,
    pub mcp_servers: bool,
    pub reasoning: bool,
    pub tools: bool,
    pub rewind_conversation: bool,
    pub rewind_files: bool,
    pub rewind_both: bool,
    /// Whether it takes tool servers on the web, if the provider says so itself.
    pub web_servers: Option<bool>,
    /// Whether instructions can be added to the provider's own.
    pub added_instructions: Option<bool>,
}

impl Capabilities {
    /// What Paseo says about any agent whose provider is not open.
    pub const CLOSED: Self = Self {
        streaming: false,
        saved_sessions: true,
        session_list: false,
        changing_modes: false,
        mcp_servers: false,
        reasoning: false,
        tools: true,
        rewind_conversation: false,
        rewind_files: false,
        rewind_both: false,
        web_servers: None,
        added_instructions: None,
    };
}

/// Tokens and money, as far as the provider says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Usage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_input_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_cost_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window_max_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window_used_tokens: Option<u64>,
}

impl Usage {
    /// This usage, with what it does not say taken from an older one.
    pub fn or(self, old: Self) -> Self {
        Self {
            input_tokens: self.input_tokens.or(old.input_tokens),
            cached_input_tokens: self.cached_input_tokens.or(old.cached_input_tokens),
            output_tokens: self.output_tokens.or(old.output_tokens),
            total_cost_usd: self.total_cost_usd.or(old.total_cost_usd),
            context_window_max_tokens: self
                .context_window_max_tokens
                .or(old.context_window_max_tokens),
            context_window_used_tokens: self
                .context_window_used_tokens
                .or(old.context_window_used_tokens),
        }
    }
}

/// The provider's own conversation behind an agent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Session {
    /// Empty until the provider can go back to the conversation.
    pub id: String,
    pub model: Option<String>,
    pub mode: Option<String>,
    /// The saved facts about the conversation leave the mode out, as older ones do. Clients then do
    /// not get it among them either.
    pub mode_left_out: bool,
    /// How hard the model thinks, if the provider says.
    pub thinking: Option<String>,
    /// The facts about the conversation do not say that the provider chooses it.
    pub thinking_left_out: bool,
    pub modes: Vec<Mode>,
    pub capabilities: Capabilities,
    /// What the user can set besides the model and the mode. The values are among
    /// [`Config::provider_options`].
    pub settings: Vec<Setting>,
    /// Options that the provider did not open with as it was asked to, and what it took instead.
    pub settled: Map<String, Value>,
    /// Facts that only this provider has.
    pub facts: Map<String, Value>,
    /// Names whose account the usage counts against, together with the model.
    pub usage_scope: Option<String>,
    /// The provider's own name for the conversation, if it is not `id`.
    pub native_handle: Option<Value>,
    /// What the provider needs to open the conversation again.
    pub metadata: Map<String, Value>,
    /// A choice that is left to the provider is `null` in [`Self::metadata`] and not missing.
    pub metadata_in_full: bool,
    /// [`Self::metadata`] tells how the conversation was opened. Later changes don't go in, except
    /// for the name that the provider gives the conversation.
    pub metadata_fixed: bool,
}

/// What a provider needs to go back to a conversation. See [`Session`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Saved {
    pub id: String,
    pub native_handle: Option<Value>,
    pub metadata: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub id: String,
    pub started_at: String,
}

/// How a turn ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Completed {
        usage: Option<Usage>,
        /// What the provider measured. The model is named without it.
        metrics: Vec<Metric>,
    },
    Failed {
        error: String,
        /// The provider's own name for the kind of error.
        code: Option<String>,
        /// What helps to find the reason.
        details: Option<String>,
    },
    Canceled {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    pub id: String,
    pub provider: String,
    pub cwd: String,
    pub workspace_id: Option<String>,
    pub title: Option<String>,
    pub labels: Map<String, Value>,
    pub metadata: Map<String, Value>,
    pub config: Config,
    /// They stay with the agent, also when it moves to another provider.
    pub variables: Variables,
    /// What the provider runs with: the user's usual options with the agent's own over them.
    pub options: Map<String, Value>,
    pub session: Session,
    pub created_at: String,
    pub updated_at: String,
    pub last_user_message_at: Option<String>,
    pub usage: Option<Usage>,
    /// What the provider measured since it opened the conversation.
    pub metrics: Vec<Metric>,
    pub last_error: Option<String>,
    pub archived_at: Option<String>,
    pub visibility: Visibility,
    /// Its provider is not there, so it can be read but not used.
    pub provider_missing: bool,
    /// The end of the daemon cut its turn short, so it goes on after the next start.
    pub interrupted: bool,
    status: Status,
    turn: Option<Turn>,
    attention: Option<Attention>,
    requests: Vec<Request>,
    next_turn: bool,
    last_turn: Option<String>,
    background: Option<Vec<Going>>,
    errands: Vec<Going>,
    awaited: usize,
    /// The title in [`Session::metadata`] before the provider put its own there. Not saved.
    title_before: Option<Value>,
    /// When a helper that the provider started changed last, while one of them works. It is not
    /// saved, because no helper outlives the daemon.
    pub subagents_work_since: Option<String>,
    /// Its conversations with other providers, before it moved to this one.
    pub former: Vec<Former>,
}

/// Environment variables that somebody chose for the program of one agent. They can be secret, so `Debug` shows
/// only their names.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Variables(BTreeMap<String, String>);

impl Variables {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(name, value)| (&**name, &**value))
    }
}

impl FromIterator<(String, String)> for Variables {
    fn from_iter<T: IntoIterator<Item = (String, String)>>(all: T) -> Self {
        Self(all.into_iter().collect())
    }
}

impl fmt::Debug for Variables {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

/// The parts of a new agent that are decided before its provider starts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub id: String,
    pub provider: String,
    pub cwd: String,
    pub workspace_id: Option<String>,
    /// The title that somebody chose. The provider gets to know it.
    pub title: Option<String>,
    /// The title until somebody chooses one. The provider does not get to know it.
    pub passing_title: Option<String>,
    pub labels: Map<String, Value>,
    pub metadata: Map<String, Value>,
    pub config: Config,
    pub variables: Variables,
    pub visibility: Visibility,
}

/// The title of an agent that nobody named: the start of the first line of its first message.
pub fn title_from(message: &str) -> Option<String> {
    let line = message.lines().find(|line| !line.trim().is_empty())?;
    let words: Vec<_> = line.split_whitespace().collect();
    let start: String = words.join(" ").chars().take(LONGEST_TITLE).collect();
    Some(start.trim().to_owned())
}

const LONGEST_TITLE: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Agent already has an active run")]
pub struct Busy;

impl Agent {
    /// Names an agent that has no name after its first message. `false` if nothing changes.
    pub fn name_after(&mut self, message: &str) -> bool {
        if self.title.is_some() || self.last_user_message_at.is_some() {
            return false;
        }
        self.title = title_from(message);
        self.title.is_some()
    }

    pub fn new(plan: Plan, session: Session, now: &str) -> Self {
        Self {
            id: plan.id,
            provider: plan.provider,
            cwd: plan.cwd,
            workspace_id: plan.workspace_id,
            title: plan.title.or(plan.passing_title),
            labels: plan.labels,
            metadata: plan.metadata,
            options: plan.config.provider_options.clone().unwrap_or_default(),
            config: plan.config,
            variables: plan.variables,
            session,
            created_at: now.into(),
            updated_at: now.into(),
            last_user_message_at: None,
            usage: None,
            metrics: vec![],
            last_error: None,
            archived_at: None,
            visibility: plan.visibility,
            provider_missing: false,
            interrupted: false,
            status: Status::Initializing,
            turn: None,
            attention: None,
            requests: vec![],
            next_turn: false,
            last_turn: None,
            background: None,
            errands: vec![],
            awaited: 0,
            title_before: None,
            subagents_work_since: None,
            former: vec![],
        }
    }

    /// An agent that was saved. Its provider only starts with the next message.
    pub fn restore(mut self, attention: Option<Attention>, last_turn: Option<String>) -> Self {
        self.status = Status::Closed;
        self.attention = attention;
        self.last_turn = last_turn;
        self
    }

    /// Leaves the agent as it is saved when the daemon stops.
    pub fn close(&mut self) {
        self.status = Status::Closed;
        self.turn = None;
        self.next_turn = false;
        self.requests.clear();
        self.background = None;
    }

    /// Takes over the provider's conversation after it was opened again. That is no use of the
    /// agent, so it keeps its place among the others.
    pub fn reopen(&mut self, session: Session) {
        self.session = session;
        self.status = Status::Initializing;
    }

    /// What was opened again can take messages.
    pub fn reopened(&mut self) {
        self.settle();
        self.status = Status::Idle;
    }

    /// The same in the middle of a turn, which goes on.
    pub fn reconnect(&mut self, session: Session) {
        self.session = session;
        self.settle();
    }

    /// Leaves the agent as after a restart of the daemon, because its conversation could not be
    /// opened again. `false` if it was like that already.
    pub fn lose(&mut self) -> bool {
        let before = (self.status, self.session.capabilities);
        self.close();
        self.usage = None;
        self.session.modes.clear();
        self.session.usage_scope = None;
        self.session.capabilities = Capabilities::CLOSED;
        before != (self.status, self.session.capabilities)
    }

    /// Notes where the provider keeps the conversation, now that it can go back to it.
    pub fn saved_as(&mut self, saved: Saved) {
        self.session.id = saved.id;
        self.session.native_handle = saved.native_handle;
        self.session.metadata = saved.metadata;
    }

    /// Notes the model that the provider chose, because nobody else did.
    pub fn chose_model(&mut self, model: String, settings: Vec<Setting>) {
        self.session.settings = settings;
        self.session.model = Some(model.clone());
        self.config.model = Some(model);
    }

    /// Notes a fact about the conversation from its provider.
    pub fn learned(&mut self, name: String, value: Value) {
        if self.session.metadata_fixed && name == "title" {
            let before = self.session.metadata.insert(name.clone(), value.clone());
            self.title_before = self.title_before.take().or(before);
        }
        self.session.facts.insert(name, value);
    }

    /// The title that the provider gets when it opens the conversation again.
    pub fn title_to_open(&self) -> Option<&str> {
        let saved = || self.session.metadata.get("title");
        self.title_before.as_ref().or_else(saved)?.as_str()
    }

    /// Notes a mode that the provider changed to, so that the conversation is opened in it again.
    pub fn changed_mode(&mut self, mode: String) {
        let fixed = self.session.metadata_fixed;
        let saved = self.session.metadata.get_mut("modeId");
        if let Some(saved) = saved.filter(|_| !fixed) {
            *saved = mode.as_str().into();
        }
        self.config.mode = Some(mode.clone());
        self.session.mode = Some(mode);
    }

    /// The last turn that ended.
    pub fn last_turn(&self) -> Option<&str> {
        self.last_turn.as_deref()
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn turn(&self) -> Option<&Turn> {
        self.turn.as_ref()
    }

    pub fn attention(&self) -> Option<&Attention> {
        self.attention.as_ref()
    }

    /// What the agent waits for the user to answer, the oldest first.
    pub fn requests(&self) -> &[Request] {
        &self.requests
    }

    /// Whether another turn follows the current one at once.
    pub fn next_turn(&self) -> bool {
        self.next_turn
    }

    /// Whether the agent has work, now or as soon as the current turn ends.
    pub fn works(&self) -> bool {
        self.turn.is_some() || self.next_turn
    }

    pub fn ready(&mut self, now: &str) {
        self.reopened();
        self.updated_at = now.into();
    }

    /// Keeps what the provider opened with, so that it is the same when it is opened again.
    fn settle(&mut self) {
        if let Some(mode) = &self.session.mode {
            self.config.mode = Some(mode.clone());
        }
        let settled = std::mem::take(&mut self.session.settled);
        if !settled.is_empty() {
            let own = self.config.provider_options.get_or_insert_default();
            own.extend(settled.clone());
            self.options.extend(settled);
        }
    }

    /// Starts a turn for a message. The user has then seen the last result.
    pub fn start(&mut self, turn: String, now: &str) -> Result<(), Busy> {
        let free = self.next_turn || matches!(self.status, Status::Idle | Status::Error);
        if self.turn.is_some() || !free {
            return Err(Busy);
        }
        self.next_turn = false;
        self.turn = Some(Turn {
            id: turn,
            started_at: now.into(),
        });
        self.status = Status::Running;
        self.last_error = None;
        self.attention = None;
        self.updated_at = now.into();
        Ok(())
    }

    /// Notes a message of the user. Those of schedules, other agents and the daemon are none.
    pub fn heard_user(&mut self, now: &str) {
        self.last_user_message_at = Some(now.into());
    }

    /// Starts a turn that the provider began by itself, such as after a background command ended.
    pub fn start_unasked(&mut self, turn: String, now: &str) -> Result<(), Busy> {
        let unread = self.attention.clone();
        self.start(turn, now)?;
        // Nobody has looked at the agent since.
        self.attention = unread.filter(|attention| attention.reason != Reason::Error);
        Ok(())
    }

    /// Announces that another turn follows the current one, so the agent does not look finished in
    /// between.
    pub fn expect_turn(&mut self) {
        self.next_turn = true;
    }

    /// Takes back [`Agent::expect_turn`]. `true` if the agent is finished by that.
    pub fn expect_no_turn(&mut self, now: &str) -> bool {
        let expected = std::mem::take(&mut self.next_turn);
        if !expected || self.turn.is_some() {
            return false;
        }
        let failed = self.last_error.is_some();
        self.rest(
            if failed {
                Reason::Error
            } else {
                Reason::Finished
            },
            now,
        );
        true
    }

    /// Asks the user something.
    pub fn ask(&mut self, request: Request, now: &str) {
        self.requests.retain(|known| known.id != request.id);
        self.requests.push(request);
        self.note_thinking();
        self.updated_at = now.into();
    }

    /// Removes a request that has its answer, if it is still there.
    pub fn answered(&mut self, request: &str, now: &str) -> Option<Request> {
        let place = self.requests.iter().position(|known| known.id == request)?;
        self.updated_at = now.into();
        self.note_thinking();
        Some(self.requests.remove(place))
    }

    /// Removes all requests, because their turn is over.
    pub fn withdraw_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// Ends the turn. `false` if that turn is not the current one, so it changes nothing.
    ///
    /// An agent that has no turn can still fail, and then `turn` is empty.
    pub fn end(&mut self, turn: &str, outcome: &Outcome, now: &str) -> bool {
        match self.turn.take_if(|current| current.id == turn) {
            Some(ended) => self.last_turn = Some(ended.id),
            None if self.turn.is_none()
                && turn.is_empty()
                && matches!(outcome, Outcome::Failed { .. }) => {}
            None => return false,
        }
        let reason = match outcome {
            Outcome::Completed { usage, .. } => {
                self.usage = match (*usage, self.usage) {
                    (Some(new), Some(old)) => Some(new.or(old)),
                    (new, old) => new.or(old),
                };
                Reason::Finished
            }
            Outcome::Canceled { .. } => Reason::Finished,
            Outcome::Failed { error, .. } => {
                self.last_error = Some(error.clone());
                Reason::Error
            }
        };
        self.note_thinking();
        self.updated_at = now.into();
        if !self.next_turn {
            self.rest(reason, now);
        }
        true
    }

    fn rest(&mut self, reason: Reason, now: &str) {
        self.status = if reason == Reason::Error {
            Status::Error
        } else {
            Status::Idle
        };
        let unread = self.attention.take();
        let same = unread.filter(|attention| attention.reason == reason);
        self.attention = (self.visibility == Visibility::Shown).then(|| {
            same.unwrap_or_else(|| Attention {
                reason,
                since: now.into(),
            })
        });
        self.updated_at = now.into();
    }

    /// Leaves it to the user whether they still want to look at an earlier result.
    pub fn attend_as_before(&mut self, before: Option<Attention>) {
        self.attention = before;
    }

    /// Notes that the user has seen the result. `false` if there was nothing to see.
    pub fn seen(&mut self) -> bool {
        self.attention.take().is_some()
    }

    /// Why the user could look at the agent again. `None` if it works, waits for an answer or asks
    /// for attention already.
    pub fn was_read(&self) -> Option<Reason> {
        let reason = match self.status {
            Status::Idle | Status::Closed => Reason::Finished,
            Status::Error => Reason::Error,
            Status::Initializing | Status::Running => return None,
        };
        (self.attention.is_none() && self.requests().is_empty()).then_some(reason)
    }

    /// Asks the user to look at the agent again. `false` if that makes no sense now.
    pub fn unread(&mut self, now: &str) -> bool {
        let Some(reason) = self.was_read() else {
            return false;
        };
        self.attention = Some(Attention {
            reason,
            since: now.into(),
        });
        if self.status == Status::Closed {
            self.updated_at = now.into();
        }
        true
    }

    /// The model that works for the agent, as the provider reports it.
    pub fn model(&self) -> Option<&str> {
        let model = self.session.model.as_ref().or(self.config.model.as_ref());
        model.map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn agent() -> Agent {
        let session = Session {
            id: "s".into(),
            model: Some("m".into()),
            mode: None,
            modes: vec![],
            capabilities: Capabilities::default(),
            ..Session::default()
        };
        let mut agent = Agent::new(Plan::default(), session, "0");
        agent.ready("1");
        agent
    }

    #[test]
    fn what_a_provider_settled_on_becomes_the_agents_own_choice() {
        let mut agent = agent();
        let map = |value: Value| value.as_object().cloned().unwrap();
        agent.config.provider_options = Some(map(json!({ "speed": "fast" })));
        agent.options = map(json!({ "speed": "fast", "usual": 1 }));
        let session = Session {
            settled: map(json!({ "speed": "default" })),
            ..Session::default()
        };
        agent.reopen(session);
        agent.reopened();
        assert_eq!(agent.updated_at, "1");
        let own = map(json!({ "speed": "default" }));
        assert_eq!(agent.config.provider_options, Some(own));
        assert_eq!(
            agent.options,
            map(json!({ "speed": "default", "usual": 1 }))
        );
        assert!(agent.session.settled.is_empty());
    }

    #[test]
    fn an_unread_result_stays_while_the_agent_works_on_by_itself() {
        let unread = |agent: &Agent| {
            let attention = agent.attention()?;
            Some((attention.reason, attention.since.clone()))
        };
        let done = Outcome::Completed {
            usage: None,
            metrics: vec![],
        };
        let failed = Outcome::Failed {
            error: "no".into(),
            code: None,
            details: None,
        };
        let mut agent = Agent::new(Plan::default(), Session::default(), "1");
        agent.ready("1");
        agent.start("a".into(), "2").unwrap();
        agent.end("a", &done, "3");
        let first = Some((Reason::Finished, "3".into()));
        assert_eq!(unread(&agent), first);
        agent.start_unasked("b".into(), "4").unwrap();
        assert_eq!(unread(&agent), first);
        agent.end("b", &done, "5");
        assert_eq!(unread(&agent), first);

        agent.start_unasked("c".into(), "6").unwrap();
        agent.end("c", &failed, "7");
        assert_eq!(unread(&agent), Some((Reason::Error, "7".into())));
        agent.start_unasked("d".into(), "8").unwrap();
        assert_eq!(unread(&agent), None);
        agent.end("d", &done, "9");
        assert_eq!(unread(&agent), Some((Reason::Finished, "9".into())));
    }

    #[test]
    fn an_agent_in_the_background_never_asks_for_attention() {
        let mut agent = agent();
        agent.visibility = Visibility::Background;
        agent.ready("1");
        agent.start("t".into(), "2").unwrap();
        let outcome = Outcome::Failed {
            error: "e".into(),
            code: None,
            details: None,
        };
        agent.end("t", &outcome, "3");
        assert_eq!((agent.status(), agent.attention()), (Status::Error, None));
    }

    #[test]
    fn usage_keeps_what_the_provider_does_not_say_again() {
        let window = Usage {
            input_tokens: Some(1),
            context_window_max_tokens: Some(100),
            ..Usage::default()
        };
        let turn = Usage {
            input_tokens: Some(2),
            ..Usage::default()
        };
        let both = Usage {
            input_tokens: Some(2),
            ..window
        };
        assert_eq!(turn.or(window), both);
    }

    #[test]
    fn a_turn_runs_ends_and_asks_to_be_read_until_the_next_message() {
        let mut agent = agent();
        agent.start("t1".into(), "2").unwrap();
        assert_eq!((agent.status(), agent.attention()), (Status::Running, None));
        assert_eq!(agent.start("t2".into(), "3"), Err(Busy));
        let usage = Some(Usage {
            output_tokens: Some(5),
            ..Usage::default()
        });
        assert!(agent.end(
            "t1",
            &Outcome::Completed {
                usage,
                metrics: vec![]
            },
            "4"
        ));
        assert_eq!((agent.status(), agent.usage), (Status::Idle, usage));
        assert_eq!(agent.attention().map(|a| a.reason), Some(Reason::Finished));
        agent.start("t2".into(), "5").unwrap();
        assert_eq!(agent.attention(), None);
    }

    #[test]
    fn only_an_agent_that_rests_and_was_read_becomes_unread() {
        let mut agent = agent();
        assert!(agent.unread("3"));
        assert!(!agent.unread("4"), "it asks for attention already");
        let expected = Attention {
            reason: Reason::Finished,
            since: "3".into(),
        };
        assert_eq!(agent.attention(), Some(&expected));
        agent.start("t".into(), "4").unwrap();
        assert!(!agent.unread("5"), "it works");
    }

    #[test]
    fn the_end_of_an_old_turn_changes_nothing() {
        let mut agent = agent();
        agent.start("t1".into(), "2").unwrap();
        let before = agent.clone();
        assert!(!agent.end(
            "t0",
            &Outcome::Failed {
                error: "late".into(),
                code: None,
                details: None,
            },
            "3"
        ));
        assert_eq!(agent, before);
    }

    #[test]
    fn a_failed_agent_can_be_tried_again() {
        let mut agent = agent();
        agent.start("t1".into(), "2").unwrap();
        agent.end(
            "t1",
            &Outcome::Failed {
                error: "no".into(),
                code: None,
                details: None,
            },
            "3",
        );
        assert_eq!(
            (agent.status(), agent.last_error.as_deref()),
            (Status::Error, Some("no"))
        );
        agent.start("t2".into(), "4").unwrap();
        assert_eq!(
            (agent.status(), &agent.last_error),
            (Status::Running, &None)
        );
    }

    #[test]
    fn an_agent_can_fail_between_turns() {
        let mut agent = agent();
        let failed = Outcome::Failed {
            error: "gone".into(),
            code: None,
            details: None,
        };
        assert!(agent.end("", &failed, "2"));
        assert_eq!((agent.status(), agent.last_turn()), (Status::Error, None));
        agent.start("t1".into(), "3").unwrap();
        assert!(!agent.end("", &failed, "4"));
        assert_eq!(agent.status(), Status::Running);
    }

    #[test]
    fn the_mode_that_the_provider_chose_counts_from_then_on() {
        let session = Session {
            mode: Some("auto".into()),
            ..Session::default()
        };
        let mut agent = Agent::new(Plan::default(), session, "0");
        assert_eq!(agent.config.mode, None);
        agent.ready("1");
        assert_eq!(agent.config.mode.as_deref(), Some("auto"));
    }

    #[test]
    fn nothing_starts_before_the_provider_is_ready() {
        let session = agent().session;
        let mut agent = Agent::new(Plan::default(), session, "0");
        assert_eq!(agent.start("t1".into(), "1"), Err(Busy));
    }

    #[test]
    fn an_agent_with_a_turn_to_come_does_not_look_finished() {
        let mut agent = agent();
        agent.start("t1".into(), "2").unwrap();
        agent.expect_turn();
        let done = Outcome::Completed {
            usage: None,
            metrics: vec![],
        };
        assert!(agent.end("t1", &done, "3"));
        assert_eq!((agent.status(), agent.attention()), (Status::Running, None));
        assert!(agent.works() && agent.turn().is_none());
        agent.start("t2".into(), "4").unwrap();
        assert!(!agent.next_turn());
        agent.end("t2", &done, "5");
        assert!(!agent.works() && agent.attention().is_some());
    }

    #[test]
    fn an_agent_finishes_when_the_turn_to_come_is_called_off() {
        let mut agent = agent();
        assert!(!agent.expect_no_turn("2"));
        agent.start("t1".into(), "2").unwrap();
        agent.expect_turn();
        agent.end(
            "t1",
            &Outcome::Completed {
                usage: None,
                metrics: vec![],
            },
            "3",
        );
        assert!(agent.expect_no_turn("4"));
        assert_eq!(agent.status(), Status::Idle);
    }

    #[test]
    fn a_request_waits_until_its_answer() {
        let request: Request = serde_json::from_value(serde_json::json!({
            "id": "r", "provider": "p", "name": "Plan", "kind": "plan"
        }))
        .unwrap();
        let mut agent = agent();
        agent.start("t1".into(), "2").unwrap();
        agent.ask(request.clone(), "3");
        agent.ask(request, "3");
        assert_eq!(agent.requests().len(), 1);
        assert!(agent.answered("r", "4").is_some() && agent.answered("r", "5").is_none());
    }

    #[test]
    fn answers_have_the_form_that_clients_send() {
        let answer = serde_json::json!({"behavior": "allow", "updatedInput": {"a": 1}});
        let read: Answer = serde_json::from_value(answer.clone()).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), answer);
        let late = serde_json::to_value(Answer::too_late("Interrupted")).unwrap();
        assert_eq!(
            late,
            serde_json::json!({"behavior": "deny", "message": "Interrupted"})
        );
    }

    #[test]
    fn the_most_urgent_agent_speaks_for_its_workspace_also_after_a_restart() {
        let quiet = agent();
        let mut runs = agent();
        runs.start("t".into(), "2").unwrap();
        let mut failed = runs.clone();
        failed.end(
            "t",
            &Outcome::Failed {
                error: "e".into(),
                code: None,
                details: None,
            },
            "3",
        );
        assert_eq!(quiet.standing(), Standing::Done);
        assert_eq!(runs.standing(), Standing::Running);
        assert_eq!(failed.standing(), Standing::Failed);
        assert_eq!(failed.standing_since(), "3");
        let all = [&quiet, &runs, &failed];
        assert_eq!(
            all.map(Agent::standing).iter().min(),
            Some(&Standing::Failed)
        );

        runs.close();
        assert_eq!((runs.turn(), runs.status()), (None, Status::Closed));
        assert_eq!(runs.standing(), Standing::Done);
        let attention = failed.attention().cloned();
        let mut back = agent().restore(attention, Some("t".into()));
        assert_eq!(back.standing(), Standing::Failed);
        back.reopen(Session::default());
        back.reopened();
        assert_eq!((back.status(), back.last_turn()), (Status::Idle, Some("t")));
        assert_eq!(back.standing(), Standing::Failed);
    }

    #[test]
    fn a_failure_is_shown_when_no_turn_follows_after_all() {
        let mut agent = agent();
        agent.start("t1".into(), "2").unwrap();
        agent.expect_turn();
        let failed = Outcome::Failed {
            error: "busy".into(),
            code: None,
            details: None,
        };
        assert!(agent.end("t1", &failed, "3"));
        assert_eq!(agent.status(), Status::Running);
        assert!(agent.expect_no_turn("4"));
        assert_eq!(agent.status(), Status::Error);
        assert_eq!(agent.attention().unwrap().reason, Reason::Error);
    }
}
