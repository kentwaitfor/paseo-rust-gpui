//! Where the entries of a conversation lie while nobody reads them. A long conversation is far too
//! large to keep in memory, so only an outline of it stays there.

use std::convert::Infallible;
use std::sync::Arc;

use super::{Entry, Item, Range, ToolStatus};

/// Keeps the entries of one conversation.
pub trait Shelf {
    type Error;

    /// The entries that begin in the rows from `first` to `last`, both included, in order. Those
    /// that left the conversation are not among them.
    fn read(&self, first: u64, last: u64) -> Result<Vec<Entry>, Self::Error>;
}

/// For a conversation that nobody saves. All of it stays in memory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unsaved;

impl Shelf for Unsaved {
    type Error = Infallible;

    fn read(&self, _: u64, _: u64) -> Result<Vec<Entry>, Infallible> {
        Ok(vec![])
    }
}

/// What the rules need to know about an entry without reading it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outline {
    pub seq_start: u64,
    pub seq_end: u64,
    /// `None` if it has every row from its first to its last one.
    ranges: Option<Box<[Range]>>,
    pub(super) turn: Option<Arc<str>>,
    pub(super) kind: Kind,
    pub(super) begins_turn: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Kind {
    /// With the id that the client gave it.
    User(Option<Box<str>>),
    Assistant,
    Reasoning,
    Call {
        id: Box<str>,
        runs: bool,
    },
    Move,
    Other,
}

impl Outline {
    pub fn of(entry: &Entry) -> Self {
        let whole = Range {
            start_seq: entry.seq_start,
            end_seq: entry.seq_end,
        };
        let kind = match &entry.item {
            Item::UserMessage {
                client_message_id, ..
            } => Kind::User(client_message_id.as_deref().map(Into::into)),
            Item::AssistantMessage { .. } => Kind::Assistant,
            Item::Reasoning { .. } => Kind::Reasoning,
            Item::ToolCall(call) => Kind::Call {
                id: (&*call.call_id).into(),
                runs: call.status == ToolStatus::Running,
            },
            item if item.is_move() => Kind::Move,
            _ => Kind::Other,
        };
        Self {
            seq_start: entry.seq_start,
            seq_end: entry.seq_end,
            ranges: (entry.source_seq_ranges != [whole])
                .then(|| entry.source_seq_ranges.as_slice().into()),
            turn: entry.turn_id.as_deref().map(Into::into),
            kind,
            begins_turn: entry.item.begins_turn(),
        }
    }

    pub(super) fn is_message(&self) -> bool {
        matches!(self.kind, Kind::User(_))
    }

    pub(super) fn is_of(&self, turn: &str) -> bool {
        self.turn.as_deref() == Some(turn)
    }

    pub(super) fn is_call(&self, call: &str) -> bool {
        matches!(&self.kind, Kind::Call { id, .. } if **id == *call)
    }

    pub(super) fn ranges(&self) -> impl Iterator<Item = Range> {
        let whole = self.ranges.is_none().then_some(Range {
            start_seq: self.seq_start,
            end_seq: self.seq_end,
        });
        whole
            .into_iter()
            .chain(self.ranges.iter().flatten().copied())
    }
}
