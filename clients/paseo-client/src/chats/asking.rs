//! Asking the daemon for pages of a chat.

use std::time::Duration;

use paseo_protocol::{
    AgentTimelineCursor, FetchAgentTimelineRequestMessage,
    FetchAgentTimelineRequestMessageDirection as Direction,
    FetchAgentTimelineRequestMessageProjection as Projection,
};

use super::following::Request;
use crate::chat::Place;
use crate::connection::QuestionId;
use crate::questions::Question;

/// How many rows a page should have. The daemon adds what is missing of the oldest turn.
const PAGE: i64 = 40;

/// How long older rows may take. The user waits for them at the top of the chat.
const PATIENCE_FOR_OLDER: Duration = Duration::from_secs(10);

/// How often a page is asked for if each is from before a rewind.
pub(super) const ATTEMPTS: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Asked {
    /// The newest rows.
    Tail,
    /// The same. The daemon hears how far the chat goes that is there.
    TailSince(Place),
    After(Place),
    Before(Place),
    /// An old prompt, with as much before as after it.
    Around(Place),
}

impl Asked {
    pub fn question(&self, agent: &str, whole_turns: bool) -> Question {
        let cursor = |place: &Place, on: i64| {
            Some(AgentTimelineCursor {
                epoch: place.epoch.to_string(),
                seq: place.seq + on,
            })
        };
        let (direction, cursor) = match self {
            Self::Tail => (Direction::Tail, None),
            Self::TailSince(place) => (Direction::Tail, cursor(place, 0)),
            Self::After(place) => (Direction::After, cursor(place, 0)),
            Self::Before(place) => (Direction::Before, cursor(place, 0)),
            Self::Around(place) => (Direction::Before, cursor(place, PAGE / 2 + 1)),
        };
        let mut question = Question::from(FetchAgentTimelineRequestMessage {
            whole_turns: whole_turns.then_some(true),
            r#type: Default::default(),
            agent_id: agent.into(),
            request_id: String::new(),
            direction: Some(direction),
            cursor,
            limit: Some(PAGE),
            projection: Some(Projection::Projected),
            merge_window: matches!(self, Self::Around(_)).then_some(true),
        });
        if matches!(self, Self::Before(_)) {
            question.patience = Some(PATIENCE_FOR_OLDER);
        }
        question
    }
}

/// What a page is for.
#[derive(Debug, Clone)]
pub(super) enum For {
    CatchUp {
        number: u64,
        request: Request,
        /// If more pages follow, the newest rows are asked for in place of all of them.
        may_overflow: bool,
        /// The chat had no page yet when this one was asked for.
        is_first: bool,
    },
    /// The newest rows, because too much was missing.
    Newest {
        number: u64,
        request: Request,
    },
    /// The daemon says that the chat is another one now.
    Replacement,
    Older,
    Jump(u64),
    /// The user goes to the end of the chat.
    Return,
    /// The daemon loaded the agent again.
    Reload(u64),
}

/// Whoever waits for a page.
#[derive(Debug, Clone)]
pub(super) struct Waiter {
    pub reason: For,
    /// The version of the agent in the directory when it asked.
    pub version: u64,
    pub attempt: u32,
}

/// A page that is asked for. Who asks for the same one waits for the same answer.
#[derive(Debug)]
pub(super) struct Fetch {
    pub question: QuestionId,
    pub agent: String,
    pub asked: Asked,
    pub waiters: Vec<Waiter>,
}
