//! How the items of a chat stand to each other. All lengths are points.

use std::collections::HashSet;
use std::sync::Arc;

use paseo_client::chat::{Content, Position, Row};
use paseo_client::creation::Boundary;
use paseo_protocol::AgentMetric;

use crate::item::Item;
use crate::timing::Timing;

/// Between two steps of the agent's work and what it says about them, and between two prompts.
const CLOSE: f32 = 4.;
const APART: f32 = 16.;

/// An item and what depends on the ones around it.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub item: Item,
    pub gap_below: f32,
    pub indent: Indent,
    /// The turn ends here. Its footer is below the item.
    pub footer: Option<Footer>,
    /// A footer follows, which has its own space above.
    pub is_close_to_footer: bool,
    /// Whether a prompt is the first or the last of several.
    pub is_first_prompt: bool,
    pub is_last_prompt: bool,
    /// No other step of the same turn follows this one.
    pub is_last_step: bool,
    /// More text may come.
    pub is_streaming: bool,
}

/// Whether something is part of an unfolded turn, which has a line along its side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Indent {
    #[default]
    None,
    /// The line of a folded turn that is open.
    Opened,
    Nested,
    LastNested,
}

/// What a finished turn shows at its end.
#[derive(Debug, Clone, PartialEq)]
pub struct Footer {
    /// The item that it tells about.
    pub id: String,
    pub timing: Option<Timing>,
    pub metrics: Vec<AgentMetric>,
    /// All replies of the turn, for copying.
    pub replies: Vec<Arc<Row>>,
    end: End,
}

/// Where a turn ends in what the daemon has of the chat.
#[derive(Debug, Clone, PartialEq)]
struct End {
    row: Option<Position>,
    /// The provider's ID of the last reply.
    message: Option<String>,
    /// What comes after the turn.
    next: Option<Position>,
}

impl Footer {
    /// Up to where a fork goes that starts here. Newer daemons take the number of a row, which
    /// `takes_rows` tells. `None` if nothing tells the end of this turn from what came later.
    pub fn boundary(&self, takes_rows: bool) -> Option<Boundary> {
        let End { row, message, next } = &self.end;
        let Some(row) = row.as_ref().filter(|_| takes_rows) else {
            return message.clone().map(Boundary::Message);
        };
        // A row can change while the next turn goes on. Then its number is one of that turn.
        let is_crossed = |next: &Position| next.epoch != row.epoch || row.seq >= next.start;
        let is_crossed = next.as_ref().is_some_and(is_crossed);
        (!is_crossed).then(|| Boundary::Row(row.clone()))
    }
}

pub(crate) struct Lanes {
    /// The settled items, and then the live ones.
    pub(crate) items: Vec<Item>,
    pub(crate) settled: usize,
    pub(crate) nested: HashSet<usize>,
    pub(crate) timings: Vec<Option<Timing>>,
}

/// Also gives the footer after the last item.
pub(crate) fn lay_out(lanes: Lanes, is_active: bool) -> (Vec<Placed>, Option<Footer>) {
    let last = lanes.items.len().checked_sub(1).filter(|_| !is_active);
    let last = last.and_then(|last| lanes.footer_source(last));
    let ends_with_footer = is_active || last.is_some();
    let placed = (0..lanes.items.len()).map(|index| {
        let item = &lanes.items[index];
        let above = index.checked_sub(1).map(|above| &lanes.items[above]);
        let below = lanes.items.get(index + 1);
        let ends_turn = below.is_some_and(|below| !item.goes_on_with(below));
        let source = ends_turn.then(|| lanes.footer_source(index)).flatten();
        let footer = source.filter(|source| Some(*source) != last);
        let goes_on = below.is_some_and(|below| below.is_step() && item.goes_on_with(below));
        Placed {
            gap_below: match below {
                Some(below) if footer.is_none() => gap(item, below),
                _ => 0.,
            },
            indent: lanes.indent(index),
            is_close_to_footer: item.reply().is_some()
                && (footer.is_some() || ends_with_footer && below.is_none()),
            footer: footer.map(|source| lanes.footer(source, below)),
            is_first_prompt: item.is_prompt() && !above.is_some_and(Item::is_prompt),
            is_last_prompt: item.is_prompt() && !below.is_some_and(Item::is_prompt),
            is_last_step: item.is_step() && !goes_on,
            is_streaming: is_active && index >= lanes.settled,
            item: item.clone(),
        }
    });
    let placed = placed.collect();
    (placed, last.map(|source| lanes.footer(source, None)))
}

impl Lanes {
    /// The last reply of the turn that ends at `end`, or else what it ends with.
    fn footer_source(&self, end: usize) -> Option<usize> {
        let mut fallback = None;
        for index in (0..=end).rev() {
            let item = &self.items[index];
            if index < end && !item.goes_on_with(&self.items[index + 1]) {
                break;
            }
            if item.reply().is_some() {
                return Some(index);
            }
            if fallback.is_none() && !item.starts_turn() {
                fallback = Some(index);
            }
        }
        fallback
    }

    fn footer(&self, source: usize, next: Option<&Item>) -> Footer {
        let item = &self.items[source];
        Footer {
            id: item.id().into(),
            timing: self.timings[source],
            metrics: item.metrics().to_vec(),
            replies: self.replies(source),
            end: End {
                row: item.position().cloned(),
                message: match item.reply().map(|row| &row.content) {
                    Some(Content::Reply(reply)) => {
                        reply.message_id.clone().filter(|id| !id.is_empty())
                    }
                    _ => None,
                },
                next: next.and_then(Item::position).cloned(),
            },
        }
    }

    /// The original leaves out what has settled if the last reply is live.
    fn replies(&self, last: usize) -> Vec<Arc<Row>> {
        if self.items[last].reply().is_none() {
            return vec![];
        }
        let lane = if last < self.settled { 0 } else { self.settled };
        let mut first = last;
        while first > lane && self.items[first - 1].goes_on_with(&self.items[first]) {
            first -= 1;
        }
        let turn = &self.items[first..=last];
        turn.iter().filter_map(Item::reply).cloned().collect()
    }

    fn indent(&self, index: usize) -> Indent {
        match &self.items[index] {
            _ if self.nested.contains(&index) && self.nested.contains(&(index + 1)) => {
                Indent::Nested
            }
            _ if self.nested.contains(&index) => Indent::LastNested,
            Item::Folded(folded) if folded.is_open => Indent::Opened,
            _ => Indent::None,
        }
    }
}

fn gap(item: &Item, below: &Item) -> f32 {
    let is_work = |item: &Item| item.is_step() || matches!(item, Item::Folded(_));
    match (item.is_prompt(), below.is_prompt()) {
        (true, true) => return CLOSE,
        (true, false) => return APART,
        (false, _) => {}
    }
    match (is_work(item), is_work(below)) {
        (true, true) => 0.,
        (true, false) if below.reply().is_some() => CLOSE,
        (false, true) if item.reply().is_some() => CLOSE,
        _ => APART,
    }
}
