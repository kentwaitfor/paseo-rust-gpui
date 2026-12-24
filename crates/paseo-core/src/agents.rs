//! Agents: what one is, and how it moves between waiting, working and done.

mod permissions;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use permissions::{Action, Answer, Request, RequestKind};

/// What the user chose when creating the agent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub model: Option<String>,
    pub mode: Option<String>,
    pub thinking: Option<String>,
    /// Settings that only the provider understands.
    pub provider_options: Option<Map<String, Value>>,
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color_tier: Option<String>,
    pub permission_tier: Option<String>,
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

/// The provider's own conversation behind an agent.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub id: String,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub modes: Vec<Mode>,
    pub capabilities: Capabilities,
    /// Names whose account the usage counts against.
    pub usage_scope: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub id: String,
    pub started_at: String,
}

/// How a turn ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Completed { usage: Option<Usage> },
    Failed { error: String },
    Canceled { reason: String },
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
    pub session: Session,
    pub created_at: String,
    pub updated_at: String,
    pub last_user_message_at: Option<String>,
    pub usage: Option<Usage>,
    pub last_error: Option<String>,
    status: Status,
    turn: Option<Turn>,
    attention: Option<Attention>,
    requests: Vec<Request>,
    next_turn: bool,
}

/// The parts of a new agent that are decided before its provider starts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub id: String,
    pub provider: String,
    pub cwd: String,
    pub workspace_id: Option<String>,
    pub title: Option<String>,
    pub labels: Map<String, Value>,
    pub metadata: Map<String, Value>,
    pub config: Config,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Agent already has an active run")]
pub struct Busy;

impl Agent {
    pub fn new(plan: Plan, session: Session, now: &str) -> Self {
        Self {
            id: plan.id,
            provider: plan.provider,
            cwd: plan.cwd,
            workspace_id: plan.workspace_id,
            title: plan.title,
            labels: plan.labels,
            metadata: plan.metadata,
            config: plan.config,
            session,
            created_at: now.into(),
            updated_at: now.into(),
            last_user_message_at: None,
            usage: None,
            last_error: None,
            status: Status::Initializing,
            turn: None,
            attention: None,
            requests: vec![],
            next_turn: false,
        }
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
        self.status = Status::Idle;
        self.updated_at = now.into();
    }

    /// Starts a turn for a message from the user, who has then seen the last result.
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
        self.last_user_message_at = Some(now.into());
        self.updated_at = now.into();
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
        self.rest(Reason::Finished, now);
        true
    }

    /// Asks the user something.
    pub fn ask(&mut self, request: Request, now: &str) {
        self.requests.retain(|known| known.id != request.id);
        self.requests.push(request);
        self.updated_at = now.into();
    }

    /// Removes a request that has its answer, if it is still there.
    pub fn answered(&mut self, request: &str, now: &str) -> Option<Request> {
        self.updated_at = now.into();
        let place = self.requests.iter().position(|known| known.id == request)?;
        Some(self.requests.remove(place))
    }

    /// Removes all requests, because their turn is over.
    pub fn withdraw_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// Ends the turn. `false` if that turn is not the current one, so it changes nothing.
    pub fn end(&mut self, turn: &str, outcome: &Outcome, now: &str) -> bool {
        if self.turn.as_ref().is_none_or(|current| current.id != turn) {
            return false;
        }
        self.turn = None;
        let reason = match outcome {
            Outcome::Completed { usage } => {
                self.usage = usage.or(self.usage);
                Reason::Finished
            }
            Outcome::Canceled { .. } => Reason::Finished,
            Outcome::Failed { error } => {
                self.last_error = Some(error.clone());
                Reason::Error
            }
        };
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
        self.attention = Some(Attention {
            reason,
            since: now.into(),
        });
        self.updated_at = now.into();
    }

    /// The model that works for the agent, as the provider reports it.
    pub fn model(&self) -> Option<&str> {
        let model = self.session.model.as_ref().or(self.config.model.as_ref());
        model.map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> Agent {
        let session = Session {
            id: "s".into(),
            model: Some("m".into()),
            mode: None,
            modes: vec![],
            capabilities: Capabilities::default(),
            usage_scope: None,
        };
        let mut agent = Agent::new(Plan::default(), session, "0");
        agent.ready("1");
        agent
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
        assert!(agent.end("t1", &Outcome::Completed { usage }, "4"));
        assert_eq!((agent.status(), agent.usage), (Status::Idle, usage));
        assert_eq!(agent.attention().map(|a| a.reason), Some(Reason::Finished));
        agent.start("t2".into(), "5").unwrap();
        assert_eq!(agent.attention(), None);
    }

    #[test]
    fn the_end_of_an_old_turn_changes_nothing() {
        let mut agent = agent();
        agent.start("t1".into(), "2").unwrap();
        let before = agent.clone();
        assert!(!agent.end(
            "t0",
            &Outcome::Failed {
                error: "late".into()
            },
            "3"
        ));
        assert_eq!(agent, before);
    }

    #[test]
    fn a_failed_agent_can_be_tried_again() {
        let mut agent = agent();
        agent.start("t1".into(), "2").unwrap();
        agent.end("t1", &Outcome::Failed { error: "no".into() }, "3");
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
        let done = Outcome::Completed { usage: None };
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
        agent.end("t1", &Outcome::Completed { usage: None }, "3");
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
}
