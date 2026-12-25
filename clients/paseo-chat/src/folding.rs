//! Folds what the agent did in a finished turn into one line, so that the prompt and the last
//! reply stay.

use std::collections::HashSet;
use std::sync::Arc;

use paseo_client::chat::{Content, Row};

use crate::item::{Folded, Item};
use crate::work::Work;

/// The turn that still runs. It folds when it ends, unless the user looks into one of its calls.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveTurn {
    /// The prompt that it answers.
    pub host: String,
    pub calls: Vec<Arc<Row>>,
}

pub(crate) struct Turns<'a> {
    /// The last turn still runs.
    pub(crate) is_last_open: bool,
    /// By the prompt above them, the turns that the user unfolded.
    pub(crate) opened: &'a HashSet<String>,
    /// And those that stay as they were while they ran.
    pub(crate) kept: &'a HashSet<String>,
}

#[derive(Default)]
pub(crate) struct Folding {
    pub(crate) items: Vec<Item>,
    /// Where the rows of unfolded turns are among the items.
    pub(crate) nested: HashSet<usize>,
    pub(crate) live: Option<LiveTurn>,
}

pub(crate) fn fold(items: &[Item], turns: &Turns<'_>) -> Folding {
    let mut folding = Folding::default();
    let mut start = 0;
    for (index, item) in items.iter().enumerate() {
        let starts = match index.checked_sub(1) {
            Some(before) => !items[before].goes_on_with(item),
            None => item.starts_turn(),
        };
        if starts {
            folding.add(items, start..index, turns);
            folding.items.push(item.clone());
            start = index + 1;
        }
    }
    folding.add(items, start..items.len(), turns);
    folding
}

impl Folding {
    /// Adds what follows the first row of a turn.
    fn add(&mut self, all: &[Item], range: std::ops::Range<usize>, turns: &Turns<'_>) {
        let host = range.start.checked_sub(1).map(|host| &all[host]);
        // The original also takes a call that no prompt came before.
        let host = host.filter(|host| host.is_prompt() || host.is_tool_call());
        let is_open = range.end == all.len() && turns.is_last_open;
        let items = &all[range];
        let Some(host) = host else {
            return self.items.extend_from_slice(items);
        };
        if is_open {
            self.live = Some(LiveTurn {
                host: host.id().into(),
                calls: items
                    .iter()
                    .filter(|item| !item.starts_turn())
                    .flat_map(Item::calls)
                    .cloned()
                    .collect(),
            });
        }
        let reply = items.iter().rposition(|item| item.reply().is_some());
        let (work, rest) = items.split_at(reply.unwrap_or_default());
        if is_open || work.is_empty() || turns.kept.contains(host.id()) {
            return self.items.extend_from_slice(items);
        }
        let counted = Work::of(work.iter().flat_map(Item::calls));
        let has_replies = work.iter().any(|item| item.reply().is_some());
        if !has_replies && !counted.has_actions() {
            return self.items.extend_from_slice(items);
        }
        let is_open = turns.opened.contains(host.id());
        self.items.push(Item::Folded(Arc::new(Folded {
            id: format!("turn-summary:{}", host.id()),
            host: host.id().into(),
            position: host.position().cloned(),
            turn: host.turn().map(Into::into),
            time: host.time(),
            is_open,
            work: counted,
            items: work.iter().filter(|item| !stays(item)).cloned().collect(),
        })));
        for item in work {
            if stays(item) {
                self.items.push(item.clone());
            } else if is_open {
                // Every call shows then, without groups.
                let rows = match item {
                    Item::Group(group) => group.calls.iter().cloned().map(Item::Row).collect(),
                    item => vec![item.clone()],
                };
                let first = self.items.len();
                self.nested.extend(first..first + rows.len());
                self.items.extend(rows);
            }
        }
        self.items.extend_from_slice(rest);
    }
}

/// Whether it shows although its turn is folded.
fn stays(item: &Item) -> bool {
    item.starts_turn()
        || matches!(item, Item::Row(row) if matches!(row.content, Content::Compaction(_)))
}
