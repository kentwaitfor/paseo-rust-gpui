//! What is said and done in the chat of one agent: the rows to show, kept in order.
//!
//! The daemon numbers everything that happens in a chat. A client gets it twice: live, piece by
//! piece, and as pages of finished rows. [`Chat`] makes the same rows of both, and notices when it
//! missed something.

mod kept;
mod live;
mod metrics;
mod page;
mod prompt;
mod reduce;
mod replace;
mod row;
mod tasks;
pub(crate) mod text;
mod tool_call;

pub use kept::{KeptChat, KeptStretch};
pub use live::{Heard, Live, LiveEvent};
pub use metrics::starts_turn;
pub use page::{Page, PageContext, Running, Taken};
pub use row::{
    Compaction, Content, Image, Level, Notice, Picture, Plugin, Position, Prompt, ProviderSwitch,
    Reply, Row, Switched, Task, TaskList, TaskNews, TaskStatus, Thought, Time, ToolCall,
    ToolStatus,
};

use std::collections::HashSet;
use std::sync::Arc;

/// The rows of a chat, and how much of it they cover.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chat {
    pub rows: Rows,
    /// `None` before the first page, and for a chat in which nothing happened yet.
    pub coverage: Option<Coverage>,
}

/// The rows in two parts, one after the other. Only the second changes all the time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rows {
    pub settled: Vec<Arc<Row>>,
    /// The reply or the thought that is coming in, and what waits with it.
    pub live: Vec<Arc<Row>>,
}

/// Which part of the chat is there without a gap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coverage {
    /// The history that the numbers belong to. The daemon starts another one when it lost this.
    pub epoch: Arc<str>,
    pub start: i64,
    pub end: i64,
    /// Where the current provider took over.
    pub segment: Option<i64>,
    /// Older parts that are there as well, after a jump to an old prompt.
    pub islands: Vec<Stretch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stretch {
    pub start: i64,
    pub end: i64,
    pub has_older: Option<bool>,
}

/// Up to where a client knows a chat, and after which it asks for more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub epoch: Arc<str>,
    pub seq: i64,
}

impl Coverage {
    fn new(epoch: &Arc<str>, start: i64, end: i64) -> Self {
        Self {
            epoch: epoch.clone(),
            start,
            end,
            segment: None,
            islands: vec![],
        }
    }

    #[must_use]
    pub fn end_place(&self) -> Place {
        Place {
            epoch: self.epoch.clone(),
            seq: self.end,
        }
    }

    /// Adds a stretch. What touches becomes one.
    fn add(&mut self, added: Stretch) {
        let own = Stretch {
            start: self.start,
            end: self.end,
            has_older: None,
        };
        let mut all = vec![own];
        all.append(&mut self.islands);
        all.push(added);
        all.sort_by_key(|one| (one.start, one.end));
        let mut merged: Vec<Stretch> = vec![];
        for one in all {
            match merged.last_mut() {
                Some(last) if one.start <= last.end + 1 => last.end = last.end.max(one.end),
                _ => merged.push(one),
            }
        }
        let is_own = |one: &Stretch| one.start <= self.end && one.end >= self.end;
        if let Some(index) = merged.iter().position(is_own) {
            let own = merged.remove(index);
            (self.start, self.end) = (own.start, own.end);
        }
        self.islands = merged;
    }
}

impl Rows {
    /// Puts the live rows with the settled ones, unless they are there already.
    pub(crate) fn settle(&mut self) {
        let mut new = std::mem::take(&mut self.live);
        if !new.is_empty() {
            let known: HashSet<&str> = self.settled.iter().map(|row| &*row.id).collect();
            new.retain(|row| !known.contains(&*row.id));
        }
        finish_thoughts(&mut new);
        self.settled.append(&mut new);
    }

    /// The task list that the agent wrote last.
    pub(crate) fn last_tasks(&self) -> Vec<Task> {
        let mut rows = self.live.iter().rev().chain(self.settled.iter().rev());
        let list = rows.find_map(|row| match &row.content {
            Content::Tasks(list) => Some(list.tasks.clone()),
            _ => None,
        });
        list.unwrap_or_default()
    }

    /// Shows what the user sends before the daemon has it.
    pub fn send(&mut self, prompt: Row, switch: Option<Row>) {
        let lane = if self.live.is_empty() {
            &mut self.settled
        } else {
            &mut self.live
        };
        lane.extend(switch.into_iter().chain([prompt]).map(Arc::new));
    }

    /// Takes back what could not be sent. What the daemon has already stays.
    pub fn unsend(&mut self, client_id: &str) {
        for lane in [&mut self.settled, &mut self.live] {
            lane.retain(|row| match &row.content {
                Content::ProviderSwitch(switch) => {
                    row.position.is_some() || switch.pending.as_deref() != Some(client_id)
                }
                Content::Prompt(prompt) => {
                    prompt.client_id.as_deref() != Some(client_id) || !row.is_unconfirmed()
                }
                _ => true,
            });
        }
    }

    /// Takes out what a rewind took back: every row that started in between. A row that started
    /// earlier and changed later stays.
    fn retire(&mut self, epoch: &str, from: i64, until: i64) {
        for lane in [&mut self.settled, &mut self.live] {
            lane.retain(|row| {
                !row.position_in(epoch)
                    .is_some_and(|at| (from..until).contains(&at.start))
            });
        }
    }
}

fn finish_thought(row: &mut Arc<Row>) {
    if let Content::Thought(Thought {
        is_streaming: true, ..
    }) = row.content
        && let Content::Thought(thought) = &mut Arc::make_mut(row).content
    {
        thought.is_streaming = false;
    }
}

fn finish_thoughts(rows: &mut [Arc<Row>]) {
    rows.iter_mut().for_each(finish_thought);
}
