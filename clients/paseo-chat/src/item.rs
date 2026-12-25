//! What stands in a chat: its rows, and what takes the place of some of them.

use std::sync::Arc;

use paseo_client::chat::{Content, Position, Row, Time, ToolStatus, starts_turn};
use paseo_protocol::{AgentMessageSender, AgentMetric};

use crate::work::Work;

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Row(Arc<Row>),
    Message(Arc<Message>),
    Group(Arc<Group>),
    Folded(Arc<Folded>),
}

/// What another agent wrote. It looks like a prompt.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub id: String,
    pub position: Option<Position>,
    pub turn: Option<String>,
    pub time: Time,
    pub text: String,
    pub sender: AgentMessageSender,
}

/// Two or more tool calls and thoughts in a row, shown as one line.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// The one of its first call, so that it stays while calls come in.
    pub id: String,
    pub position: Option<Position>,
    /// The call that gives the group its turn, time and figures.
    host: Arc<Row>,
    pub calls: Vec<Arc<Row>>,
    pub work: Work,
    pub is_running: bool,
}

/// The line that stands for all that an agent did before its last reply.
#[derive(Debug, Clone, PartialEq)]
pub struct Folded {
    pub id: String,
    /// The prompt above it.
    pub host: String,
    pub position: Option<Position>,
    pub turn: Option<String>,
    pub time: Time,
    /// Then the rows follow it.
    pub is_open: bool,
    pub work: Work,
    /// What it stands for, without what stays visible.
    pub items: Vec<Item>,
}

pub(crate) fn is_running(call: &Row) -> bool {
    match &call.content {
        Content::Thought(thought) => thought.is_streaming,
        Content::ToolCall(call) => call.status == ToolStatus::Running,
        _ => false,
    }
}

impl Group {
    /// Takes the turn, time and figures of the call at `host`.
    pub(crate) fn new(calls: Vec<Arc<Row>>, host: usize) -> Self {
        let host = calls[host].clone();
        // It starts with the first call and has the number of the last.
        let position = host.position.clone().map(|own| match &calls[0].position {
            Some(first) if first.epoch == own.epoch => Position {
                start: first.start.min(own.start),
                ..own
            },
            _ => own,
        });
        Self {
            id: calls[0].id.clone(),
            position,
            host,
            work: Work::of(&calls),
            is_running: calls.iter().any(|call| is_running(call)),
            calls,
        }
    }
}

impl Item {
    pub fn id(&self) -> &str {
        match self {
            Self::Row(own) => &own.id,
            Self::Message(own) => &own.id,
            Self::Group(own) => &own.id,
            Self::Folded(own) => &own.id,
        }
    }

    pub fn position(&self) -> Option<&Position> {
        match self {
            Self::Row(own) => own.position.as_ref(),
            Self::Message(own) => own.position.as_ref(),
            Self::Group(own) => own.position.as_ref(),
            Self::Folded(own) => own.position.as_ref(),
        }
    }

    pub fn turn(&self) -> Option<&str> {
        match self {
            Self::Row(own) => own.turn.as_deref(),
            Self::Message(own) => own.turn.as_deref(),
            Self::Group(own) => own.host.turn.as_deref(),
            Self::Folded(own) => own.turn.as_deref(),
        }
    }

    pub fn time(&self) -> Time {
        match self {
            Self::Row(own) => own.time,
            Self::Message(own) => own.time,
            Self::Group(own) => own.host.time,
            Self::Folded(own) => own.time,
        }
    }

    /// Figures of the turn that it ends.
    pub fn metrics(&self) -> &[AgentMetric] {
        match self {
            Self::Row(own) => &own.metrics,
            Self::Group(own) => &own.host.metrics,
            Self::Message(_) | Self::Folded(_) => &[],
        }
    }

    /// The row that it is, or whose place it takes.
    fn row(&self) -> Option<&Row> {
        match self {
            Self::Row(own) => Some(own),
            Self::Group(own) => Some(&own.host),
            Self::Message(_) | Self::Folded(_) => None,
        }
    }

    /// The tool calls and thoughts that it stands for.
    pub(crate) fn calls(&self) -> &[Arc<Row>] {
        match self {
            Self::Row(own) if matches!(own.content, Content::ToolCall(_) | Content::Thought(_)) => {
                std::slice::from_ref(own)
            }
            Self::Group(own) => &own.calls,
            _ => &[],
        }
    }

    pub(crate) fn is_prompt(&self) -> bool {
        matches!(self, Self::Message(_))
            || matches!(self, Self::Row(row) if matches!(row.content, Content::Prompt(_)))
    }

    /// The row, if it is a reply.
    pub(crate) fn reply(&self) -> Option<&Arc<Row>> {
        match self {
            Self::Row(row) if matches!(row.content, Content::Reply(_)) => Some(row),
            _ => None,
        }
    }

    pub(crate) fn is_tool_call(&self) -> bool {
        self.row()
            .is_some_and(|row| matches!(row.content, Content::ToolCall(_)))
    }

    /// Whether it is a step of the agent's work.
    pub(crate) fn is_step(&self) -> bool {
        self.row().is_some_and(|row| {
            matches!(
                row.content,
                Content::ToolCall(_) | Content::Thought(_) | Content::Tasks(_)
            )
        })
    }

    /// Whether a turn starts here, if the daemon does not say which turns there are.
    pub(crate) fn starts_turn(&self) -> bool {
        matches!(self, Self::Message(_)) || self.row().is_some_and(starts_turn)
    }

    /// Whether `next` belongs to the same turn. Each prompt starts one here, also a prompt that
    /// the daemon counts to the turn that ran already.
    pub(crate) fn goes_on_with(&self, next: &Self) -> bool {
        if next.is_prompt() {
            return false;
        }
        match (self.turn(), next.turn()) {
            (Some(own), Some(next)) => own == next,
            _ => !next.starts_turn(),
        }
    }
}
