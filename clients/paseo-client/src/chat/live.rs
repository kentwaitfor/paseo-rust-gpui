//! What the daemon tells of a chat while it happens.

use std::collections::HashSet;

use paseo_protocol::{AgentStreamEventPayload as Event, AgentTimelineItemPayload as Item};

use super::prompt::{self, Unknown};
use super::reduce::{ItemStep, Step, What, goes_on, interrupted_reply, last_reply, reduce};
use super::row::{Position, Row, Task, Time};
use super::{Chat, Coverage, Place, Rows, finish_thoughts, tasks};

/// One thing that the daemon tells live.
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub event: LiveEvent,
    /// Only what becomes part of the history has a place.
    pub place: Option<Place>,
    pub time: Time,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    Agent(Event),
    /// The chat went back to an earlier prompt. Everything since this number is gone.
    Rewind {
        from: i64,
    },
}

/// What came of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Heard {
    /// Prompts of this client that the daemon has now.
    pub confirmed: Vec<String>,
    /// Something is missing. Nothing changed, and what comes after this place has to be asked for.
    pub missing_after: Option<Place>,
    /// The task list that the agent wrote.
    pub tasks: Option<Vec<Task>>,
}

enum Order {
    First,
    Next,
    Known,
    OtherEpoch,
    Gap,
}

fn order_of(coverage: Option<&Coverage>, place: &Place) -> Order {
    match coverage {
        // A chat was empty when it was last up to date, so any later row says that one is missing.
        None if place.seq == 1 => Order::First,
        None => Order::Gap,
        Some(own) if own.epoch != place.epoch => Order::OtherEpoch,
        Some(own) if place.seq <= own.end => Order::Known,
        Some(own) if place.seq == own.end + 1 => Order::Next,
        Some(_) => Order::Gap,
    }
}

impl Chat {
    /// Takes in one live event. `is_synced` says that the chat had its first page. Until then the
    /// events only go on top of what there is, in the order in which they come.
    pub fn hear(&mut self, live: &Live, is_synced: bool) -> Heard {
        let mut heard = Heard::default();
        let event = match &live.event {
            LiveEvent::Agent(event) => event,
            LiveEvent::Rewind { from } => {
                if let Some(place) = &live.place {
                    heard.missing_after = self.rewind(place, *from, is_synced);
                }
                return heard;
            }
        };
        let item = match event {
            Event::Timeline(own) => Some(&own.item),
            _ => None,
        };
        let mut old = Rows::default();
        let place = live.place.as_ref().filter(|_| item.is_some());
        if let Some(place) = place.filter(|_| is_synced) {
            match order_of(self.coverage.as_ref(), place) {
                Order::First => self.start_at(place),
                Order::OtherEpoch if place.seq == 1 => {
                    old = std::mem::take(&mut self.rows);
                    self.start_at(place);
                }
                Order::Next => self.end_at(place),
                Order::Known => return heard,
                Order::Gap | Order::OtherEpoch => {
                    let own = self.coverage.as_ref().map(Coverage::end_place);
                    let start = || Place {
                        epoch: place.epoch.clone(),
                        seq: 0,
                    };
                    heard.missing_after = Some(own.unwrap_or_else(start));
                    return heard;
                }
            }
        }
        let position = place.map(|place| Position {
            epoch: place.epoch.clone(),
            start: place.seq,
            seq: place.seq,
        });
        let step = Step {
            what: what_of(event),
            time: live.time,
            position: position.as_ref(),
            is_live: true,
        };
        heard.confirmed = if is_synced {
            self.rows.apply(step)
        } else {
            self.rows.overlay(step)
        };
        // The original only draws the part that the event changed, so the other one stays from
        // the chat before.
        if self.rows.settled.is_empty() {
            self.rows.settled.append(&mut old.settled);
        }
        if self.rows.live.is_empty() {
            self.rows.live.append(&mut old.live);
        }
        if let (Some(Item::ProviderSwitch(_)), Some(place)) = (item, place) {
            let own = self.coverage.take().filter(|own| own.epoch == place.epoch);
            let mut own = own.unwrap_or_else(|| Coverage::new(&place.epoch, place.seq, place.seq));
            own.segment = own.segment.max(Some(place.seq));
            self.coverage = Some(own);
        }
        if let Some(Item::Todo(list)) = item {
            heard.tasks = Some(list.items.iter().map(tasks::task_of).collect());
        }
        heard
    }

    fn start_at(&mut self, place: &Place) {
        self.coverage = Some(Coverage::new(&place.epoch, place.seq, place.seq));
    }

    fn end_at(&mut self, place: &Place) {
        if let Some(own) = &mut self.coverage {
            own.end = place.seq;
        }
    }

    fn rewind(&mut self, place: &Place, from: i64, is_synced: bool) -> Option<Place> {
        if is_synced {
            match order_of(self.coverage.as_ref(), place) {
                Order::First => self.start_at(place),
                Order::Next => self.end_at(place),
                Order::Gap => return self.coverage.as_ref().map(Coverage::end_place),
                Order::Known | Order::OtherEpoch => return None,
            }
        }
        self.rows.retire(&place.epoch, from, place.seq);
        None
    }
}

fn what_of(event: &Event) -> What<'_> {
    match event {
        Event::Timeline(own) => What::Item(ItemStep {
            provider: &own.provider,
            item: &own.item,
            turn: own.turn_id.as_deref(),
            metrics: own.turn_metrics.as_deref().unwrap_or_default(),
        }),
        Event::TurnCompleted(own) => What::TurnCompleted {
            metrics: own.metrics.as_deref().unwrap_or_default(),
            turn: own.turn_id.as_deref(),
        },
        Event::TurnFailed(_) | Event::TurnCanceled(_) => What::TurnEnded,
        Event::PermissionRequested(_) | Event::PermissionResolved(_) => What::Permission,
        Event::ThreadStarted(_) | Event::TurnStarted(_) | Event::AttentionRequired(_) => {
            What::Other
        }
    }
}

/// What comes in pieces.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Streamed {
    Reply,
    Thought,
}

fn streamed(row: &Row) -> Option<Streamed> {
    let thought = row.thought().map(|_| Streamed::Thought);
    row.reply().map(|_| Streamed::Reply).or(thought)
}

impl Rows {
    /// Before the first page there is only one row of events, which waits in the live part.
    fn overlay(&mut self, step: Step<'_>) -> Vec<String> {
        if let What::Item(ItemStep {
            item: Item::UserMessage(said),
            turn,
            ..
        }) = step.what
        {
            let confirmed = prompt::hear(self, said, turn, step, Unknown::Live);
            return confirmed.into_iter().collect();
        }
        reduce(&mut self.live, step, None);
        vec![]
    }

    /// Adds one step at the end. Replies and thoughts grow in the live part, and everything else
    /// settles them first.
    pub(super) fn apply(&mut self, step: Step<'_>) -> Vec<String> {
        let own = match step.what {
            What::Item(own) => own,
            What::TurnCompleted { .. } | What::TurnEnded => {
                self.settle();
                finish_thoughts(&mut self.settled);
                reduce(&mut self.settled, step, None);
                return vec![];
            }
            What::Permission | What::Other => {
                let thinks = self.live.last().is_some_and(|row| row.thought().is_some());
                if thinks && matches!(step.what, What::Permission) {
                    self.settle();
                }
                reduce(&mut self.settled, step, None);
                return vec![];
            }
        };
        let (kind, message_id) = match own.item {
            Item::UserMessage(said) => {
                let confirmed = prompt::hear(self, said, own.turn, step, Unknown::Settled);
                return confirmed.into_iter().collect();
            }
            Item::AssistantMessage(said) => (Streamed::Reply, said.message_id.as_deref()),
            Item::Reasoning(_) => (Streamed::Thought, None),
            _ => {
                self.settle();
                reduce(&mut self.settled, step, None);
                return vec![];
            }
        };
        if !self.live_goes_on(kind, message_id, own.turn) {
            self.settle();
        }
        if self.live.is_empty()
            && let Some(index) = self.resumed(kind, message_id, own.turn, step)
        {
            // Notices that came after the reply go along, so that they stay below it.
            self.live = self.settled.split_off(index);
        }
        let has_reply = self.live.iter().any(|row| row.reply().is_some());
        let is_new_reply = kind == Streamed::Reply && !has_reply;
        let taken: Option<HashSet<&str>> =
            is_new_reply.then(|| self.settled.iter().map(|row| &*row.id).collect());
        reduce(&mut self.live, step, taken.as_ref());
        vec![]
    }

    /// Whether a piece belongs to what is live now.
    fn live_goes_on(&self, kind: Streamed, message_id: Option<&str>, turn: Option<&str>) -> bool {
        let from_end = self.live.iter().rev();
        let mut until_prompt = from_end.take_while(|row| row.prompt().is_none());
        let Some(last) = until_prompt.find(|row| streamed(row).is_some()) else {
            return false;
        };
        streamed(last) == Some(kind)
            && match last.reply() {
                Some(reply) => message_id.is_none() || reply.message_id.as_deref() == message_id,
                None => last.turn.as_deref() == turn,
            }
    }

    /// The settled row that a piece goes on with.
    fn resumed(
        &self,
        kind: Streamed,
        message_id: Option<&str>,
        turn: Option<&str>,
        step: Step<'_>,
    ) -> Option<usize> {
        let settled = &self.settled;
        match kind {
            Streamed::Thought => {
                let last = settled.last()?;
                let both = last.position.is_some() && step.position.is_some();
                (both && goes_on(last, turn, step.position)).then(|| settled.len() - 1)
            }
            Streamed::Reply => last_reply(settled, message_id).or_else(|| {
                let id = message_id.filter(|_| step.is_live)?;
                interrupted_reply(settled, id, turn)
            }),
        }
    }
}
