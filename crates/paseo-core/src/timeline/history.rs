//! The conversation as numbered rows. A reader that was away asks for what came after a number,
//! so no number is ever used twice.

use std::collections::{BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use super::{Item, append_text, same_text};

/// Numbers from `start_seq` to `end_seq`, both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Range {
    pub start_seq: u64,
    pub end_seq: u64,
}

/// A fact about a turn, shown under its last row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metric {
    pub label: String,
    pub value: String,
    /// "ok" if the value is a good one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<String>,
}

impl Metric {
    pub fn new(label: &str, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            tone: None,
        }
    }
}

/// One or more rows shown as one, such as the pieces of a message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub provider: String,
    pub item: Item,
    pub timestamp: String,
    pub seq_start: u64,
    pub seq_end: u64,
    /// The rows it is made of. Rows between them can belong to other entries.
    pub source_seq_ranges: Vec<Range>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_metrics: Option<Vec<Metric>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// How rows were joined: `assistant_merge`, `reasoning_merge` or `tool_lifecycle`.
    pub collapsed: Vec<String>,
    /// The provider's name for a message of the user that Paseo passed on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_message_id: Option<String>,
    /// How the provider writes that message, which can hold more than the conversation shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_prompt_text: Option<String>,
    /// The provider did not take this message.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rejected: bool,
}

impl Entry {
    fn is_message(&self) -> bool {
        matches!(self.item, Item::UserMessage { .. })
    }
}

/// The user went back to an earlier message, so the entries that began in the rows from
/// `retire_from_seq` up to `seq` left the conversation. It has a number of its own, `seq`, so that
/// readers learn of it in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Retirement {
    pub seq: u64,
    pub retire_from_seq: u64,
}

/// What left a conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Retired {
    /// In order.
    pub retirements: Vec<Retirement>,
    /// Turns that have no entry left.
    pub turns: HashSet<String>,
    pub tool_calls: HashSet<String>,
}

/// Which part of a conversation to read. The numbers are of rows the reader has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Latest,
    After(u64),
    Before(u64),
}

/// A part of a conversation. It covers every row from `start_seq` to `end_seq`.
#[derive(Debug, Clone, PartialEq)]
pub struct Page<'a> {
    pub entries: Vec<&'a Entry>,
    pub start_seq: Option<u64>,
    pub end_seq: Option<u64>,
    pub has_older: bool,
    pub has_newer: bool,
    /// Those with a number in this part. Neighbors with nothing left between them are one.
    pub retirements: Vec<Retirement>,
}

/// What a new row did to a conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct Appended<'a> {
    pub seq: u64,
    /// The entry that the row is in now.
    pub entry: &'a Entry,
    /// The row became part of an entry that was there before.
    pub joined: bool,
}

/// The conversation of one agent.
#[derive(Debug, Clone, PartialEq)]
pub struct History {
    /// Changes when the numbering starts again, so that a reader knows its numbers are old.
    pub epoch: String,
    entries: Vec<Entry>,
    next_seq: u64,
    retired: Retired,
    /// The number of the last move to another provider, or 0. What came before it belongs to
    /// conversations that the provider does not know.
    segment_start: u64,
}

impl History {
    pub fn new(epoch: String) -> Self {
        Self {
            epoch,
            entries: vec![],
            next_seq: 1,
            retired: Retired::default(),
            segment_start: 0,
        }
    }

    /// A conversation that was saved. `next_seq` can be past the last entry.
    pub fn restore(epoch: String, entries: Vec<Entry>, next_seq: u64, retired: Retired) -> Self {
        let moves = entries.iter().rfind(|entry| entry.item.is_move());
        Self {
            segment_start: moves.map_or(0, |entry| entry.seq_start),
            epoch,
            entries,
            next_seq,
            retired,
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The number that the next row gets.
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// The number of the last move to another provider, or 0.
    pub fn segment_start(&self) -> u64 {
        self.segment_start
    }

    /// The entries since the last move to another provider.
    pub fn segment(&self) -> &[Entry] {
        &self.entries[self.first_from(self.segment_start + 1)..]
    }

    /// Whether the agent moved to its provider and the user said nothing since.
    pub fn is_segment_empty(&self) -> bool {
        self.segment_start > 0 && !self.segment().iter().any(Entry::is_message)
    }

    /// Whether the agent moved to its provider, and the provider has heard nothing yet.
    pub fn is_new_to_provider(&self) -> bool {
        let heard = |entry: &Entry| {
            entry.is_message() && (!entry.rejected || entry.provider_message_id.is_some())
        };
        self.segment_start > 0 && !self.segment().iter().any(heard)
    }

    /// Notes that the provider did not take the messages of a turn. Returns their entries.
    pub fn reject(&mut self, turn: &str) -> Vec<&Entry> {
        let of_turn = |entry: &&mut Entry| {
            entry.is_message() && entry.turn_id.as_deref() == Some(turn) && !entry.rejected
        };
        let rejected = self.entries.iter_mut().filter(of_turn);
        let rejected = rejected.map(|entry| {
            entry.rejected = true;
            &*entry
        });
        rejected.collect()
    }

    /// The numbering as a reader knows it. For one who does not know that the user can go back, a
    /// new one begins each time.
    pub fn epoch_for(&self, rewinds: bool) -> String {
        epoch_for(&self.epoch, self.retirements(), rewinds)
    }

    /// How often the user went back to an earlier message.
    pub fn retirements(&self) -> usize {
        self.retired.retirements.len()
    }

    /// Takes the entries that begin at `from` or later out of the conversation, and returns them.
    pub fn retire(&mut self, from: u64) -> (Retirement, Vec<Entry>) {
        let retirement = Retirement {
            seq: self.next_seq,
            retire_from_seq: from,
        };
        self.next_seq += 1;
        let left = self.entries.split_off(self.first_from(from));
        for entry in &left {
            if let Item::ToolCall(call) = &entry.item {
                self.retired.tool_calls.insert(call.call_id.clone());
            }
            if let Some(turn) = &entry.turn_id
                && !self
                    .entries
                    .iter()
                    .any(|kept| kept.turn_id.as_ref() == Some(turn))
            {
                self.retired.turns.insert(turn.clone());
            }
        }
        self.retired.retirements.push(retirement);
        (retirement, left)
    }

    /// Whether a new row comes too late, because its turn or its tool call left the conversation.
    pub fn is_retired(&self, item: &Item, turn: Option<&str>) -> bool {
        if turn.is_some_and(|turn| self.retired.turns.contains(turn)) {
            return true;
        }
        let Item::ToolCall(later) = item else {
            return false;
        };
        self.retired.tool_calls.contains(&later.call_id) && self.tool_call(&later.call_id).is_none()
    }

    pub fn retired(&self) -> &Retired {
        &self.retired
    }

    /// Remembers what the provider calls a message that the user sent as `message`, and how it
    /// writes it. A message that was sent without an id is the first one of its turn that has no
    /// name yet. Returns the entry if something is new.
    pub fn name_message(
        &mut self,
        message: &str,
        turn: Option<&str>,
        name: &str,
        text: &str,
    ) -> Option<&Entry> {
        let known = self.entries.iter().rposition(|entry| {
            matches!(&entry.item, Item::UserMessage { client_message_id: Some(id), .. } if id == message)
        });
        let place = known.or_else(|| {
            self.entries.iter().position(|entry| {
                let without_id = matches!(
                    &entry.item,
                    Item::UserMessage {
                        client_message_id: None,
                        ..
                    }
                );
                without_id
                    && entry.provider_message_id.is_none()
                    && turn.is_some()
                    && entry.turn_id.as_deref() == turn
            })
        });
        let entry = &mut self.entries[place?];
        let (name, text) = (Some(name.to_owned()), Some(text.to_owned()));
        if (&entry.provider_message_id, &entry.provider_prompt_text) == (&name, &text) {
            return None;
        }
        (entry.provider_message_id, entry.provider_prompt_text) = (name, text);
        Some(entry)
    }

    /// The first entry that begins at this number or later.
    fn first_from(&self, seq: u64) -> usize {
        self.entries.partition_point(|entry| entry.seq_start < seq)
    }

    /// The retirements in a part of the conversation.
    fn retirements_in(&self, start: u64, end: u64) -> Vec<Retirement> {
        let mut found: Vec<Retirement> = vec![];
        let all = self.retired.retirements.iter();
        for next in all.filter(|retirement| (start..=end).contains(&retirement.seq)) {
            let last = found.last_mut().filter(|last| {
                let between = self.entries.get(self.first_from(last.seq));
                between.is_none_or(|entry| entry.seq_start >= next.retire_from_seq)
            });
            match last {
                Some(last) => {
                    last.seq = next.seq;
                    last.retire_from_seq = last.retire_from_seq.min(next.retire_from_seq);
                }
                None => found.push(*next),
            }
        }
        found
    }

    /// Adds a row. Text joins the message right before it, and an update
    /// of a tool call joins the call.
    pub fn append(
        &mut self,
        provider: &str,
        item: Item,
        turn: Option<&str>,
        now: &str,
    ) -> Appended<'_> {
        let seq = self.next_seq;
        self.next_seq += 1;
        if item.is_move() {
            // Another provider can use the same names for its turns and tool calls.
            self.segment_start = seq;
            self.retired.turns.clear();
            self.retired.tool_calls.clear();
        }
        let joins = self.joins(&item, turn, seq);
        let index = joins.map_or(self.entries.len(), |(index, _)| index);
        if let Some((_, how)) = joins {
            let entry = &mut self.entries[index];
            match (&mut entry.item, item) {
                (Item::ToolCall(call), Item::ToolCall(later)) => call.update(*later),
                (text, later) => append_text(text, &later),
            }
            entry.timestamp = now.into();
            entry.seq_end = seq;
            match entry.source_seq_ranges.last_mut() {
                Some(last) if last.end_seq + 1 == seq => last.end_seq = seq,
                _ => entry.source_seq_ranges.push(Range {
                    start_seq: seq,
                    end_seq: seq,
                }),
            }
            if !entry.collapsed.iter().any(|known| known == how) {
                entry.collapsed.push(how.into());
            }
        } else {
            let prompt = match &item {
                Item::UserMessage {
                    text,
                    client_message_id: Some(_),
                    ..
                } => Some(text.clone()),
                _ => None,
            };
            self.entries.push(Entry {
                provider: provider.into(),
                item,
                timestamp: now.into(),
                seq_start: seq,
                seq_end: seq,
                source_seq_ranges: vec![Range {
                    start_seq: seq,
                    end_seq: seq,
                }],
                turn_metrics: None,
                turn_id: turn.map(Into::into),
                collapsed: vec![],
                provider_message_id: None,
                provider_prompt_text: prompt,
                rejected: false,
            });
        }
        Appended {
            seq,
            entry: &self.entries[index],
            joined: joins.is_some(),
        }
    }

    /// Puts a turn's facts on its last message from the agent. Without one, they go on its last row
    /// that is not the user's. Returns the entry that has them now.
    pub fn set_metrics(&mut self, turn: &str, metrics: Vec<Metric>) -> Option<&Entry> {
        let mut footer = None;
        for entry in self.entries.iter_mut().rev() {
            if entry.turn_id.as_deref() != Some(turn) {
                continue;
            }
            match entry.item {
                Item::AssistantMessage { .. } => {
                    footer = Some(entry);
                    break;
                }
                Item::UserMessage { .. } => {}
                _ if footer.is_none() => footer = Some(entry),
                _ => {}
            }
        }
        let entry = footer?;
        entry.turn_metrics = Some(metrics);
        Some(entry)
    }

    /// The text of the agent's last message.
    pub fn last_message(&self) -> Option<&str> {
        self.entries
            .iter()
            .rev()
            .find_map(|entry| match &entry.item {
                Item::AssistantMessage { text, .. } => Some(text.as_str()),
                _ => None,
            })
    }

    /// The text of the agent's last message in this turn.
    pub fn last_message_of(&self, turn: &str) -> Option<&str> {
        let mut entries = self.entries.iter().rev();
        entries.find_map(|entry| match &entry.item {
            Item::AssistantMessage { text, .. } if entry.turn_id.as_deref() == Some(turn) => {
                Some(text.as_str())
            }
            _ => None,
        })
    }

    /// The user's messages with their numbers and times, for a list to jump from.
    pub fn prompts(&self) -> Vec<(u64, &str, String)> {
        let prompt = |entry: &'_ Entry| match &entry.item {
            Item::UserMessage { text, .. } => Some(preview(text)),
            _ => None,
        };
        self.entries
            .iter()
            .filter_map(|entry| Some((entry.seq_start, &*entry.timestamp, prompt(entry)?)))
            .collect()
    }

    /// At most `limit` entries, or all with 0. The latest part can hold more, because it must
    /// cover every row after its start.
    ///
    /// With `whole_turns` the latest and earlier parts hold more, so that they do not begin or end
    /// in the middle of a turn.
    pub fn page(&self, part: Part, limit: usize, whole_turns: bool) -> Page<'_> {
        let max = self.next_seq - 1;
        let limit = if limit == 0 { usize::MAX } else { limit };
        let count = self.entries.len();
        let empty = |has_older, has_newer| Page {
            entries: vec![],
            start_seq: None,
            end_seq: None,
            has_older,
            has_newer,
            retirements: vec![],
        };
        match part {
            Part::Latest if max == 0 => empty(false, false),
            Part::Latest if count == 0 => Page {
                start_seq: Some(1),
                end_seq: Some(max),
                retirements: self.retirements_in(1, max),
                ..empty(false, false)
            },
            Part::Before(seq) if count == 0 => empty(seq > max.min(1), seq <= max),
            Part::Latest => {
                let mut start = self.covered_from(count.saturating_sub(limit));
                if whole_turns {
                    start = self.turn_from(start);
                }
                let start_seq = self.entries[start].seq_start;
                Page {
                    entries: self.entries[start..].iter().collect(),
                    start_seq: Some(start_seq),
                    end_seq: Some(max),
                    has_older: start > 0,
                    has_newer: false,
                    retirements: self.retirements_in(start_seq, max),
                }
            }
            Part::After(seq) if seq >= max => empty(true, false),
            Part::After(seq) => {
                let (shown, end) = self.after(seq, max, limit);
                Page {
                    entries: shown
                        .into_iter()
                        .map(|index| &self.entries[index])
                        .collect(),
                    start_seq: Some(seq + 1),
                    end_seq: Some(end),
                    has_older: seq > 0,
                    has_newer: end < max,
                    retirements: self.retirements_in(seq + 1, end),
                }
            }
            Part::Before(seq) => {
                let end = seq.saturating_sub(1).min(max);
                let mut after = self.entries.partition_point(|entry| entry.seq_start <= end);
                if after == 0 {
                    return empty(false, true);
                }
                let mut start = after.saturating_sub(limit);
                let mut end = end;
                if whole_turns {
                    start = self.turn_from(start);
                    while after < count && self.same_turn(after) {
                        after += 1;
                    }
                    end = self
                        .entries
                        .get(after)
                        .map_or(max, |next| next.seq_start - 1);
                }
                let start_seq = self.entries[start].seq_start;
                Page {
                    entries: self.entries[start..after].iter().collect(),
                    start_seq: Some(start_seq),
                    end_seq: Some(end),
                    has_older: start > 0,
                    has_newer: end < max,
                    retirements: self.retirements_in(start_seq, end),
                }
            }
        }
    }

    /// The entries with rows after `seq`, and the last row that they cover without a gap. Rows that
    /// left the conversation count as covered. Each retirement counts as an entry, so that a part
    /// stays small however many it passes.
    fn after(&self, seq: u64, max: u64, limit: usize) -> (BTreeSet<usize>, u64) {
        let mut pieces: Vec<(Range, usize)> = vec![];
        for (index, entry) in self.entries.iter().enumerate() {
            let newer = entry
                .source_seq_ranges
                .iter()
                .filter(|range| range.end_seq > seq);
            pieces.extend(newer.map(|range| (*range, index)));
        }
        pieces.sort_unstable_by_key(|(range, _)| range.start_seq);
        let retired = self.retired.retirements.iter().map(|own| own.seq);
        let mut retired = retired.filter(|number| *number > seq).peekable();
        let mut pieces = pieces.into_iter().peekable();
        let mut shown = BTreeSet::new();
        let mut passed = 0;
        let mut end = seq;
        while end < max {
            let full = shown.len() + passed >= limit;
            match pieces.peek() {
                Some((range, index)) if range.start_seq <= end + 1 => {
                    if full && !shown.contains(index) {
                        break;
                    }
                    shown.insert(*index);
                    end = range.end_seq;
                    pieces.next();
                }
                next => {
                    if full {
                        break;
                    }
                    let next = next.map_or(max, |(range, _)| range.start_seq - 1);
                    let retirement = retired.next_if(|number| *number <= next);
                    passed += usize::from(retirement.is_some());
                    end = retirement.unwrap_or(next);
                }
            }
        }
        (shown, end)
    }

    /// Where a part has to start to cover every row after it. An entry further up can have rows
    /// between the ones of later entries.
    fn covered_from(&self, mut start: usize) -> usize {
        while let Some(up) =
            (0..start).find(|&index| self.entries[index].seq_end > self.entries[start].seq_start)
        {
            start = up;
        }
        start
    }

    fn turn_from(&self, mut start: usize) -> usize {
        loop {
            while start > 0 && self.same_turn(start) {
                start -= 1;
            }
            let covered = self.covered_from(start);
            if covered == start {
                return start;
            }
            start = covered;
        }
    }

    /// Whether an entry goes on with the turn of the one before it.
    fn same_turn(&self, index: usize) -> bool {
        let (before, entry) = (&self.entries[index - 1], &self.entries[index]);
        match (&before.turn_id, &entry.turn_id) {
            (Some(before), Some(turn)) => before == turn,
            _ => !entry.item.begins_turn(),
        }
    }

    /// The latest entry of a tool call of the agent's provider.
    fn tool_call(&self, id: &str) -> Option<usize> {
        let is_it =
            |entry: &Entry| matches!(&entry.item, Item::ToolCall(call) if call.call_id == id);
        let place = self.segment().iter().rposition(is_it)?;
        Some(self.entries.len() - self.segment().len() + place)
    }

    fn joins(&self, item: &Item, turn: Option<&str>, seq: u64) -> Option<(usize, &'static str)> {
        if let Item::ToolCall(later) = item {
            let earlier = self.tool_call(&later.call_id)?;
            let same_turn = self.entries[earlier].turn_id.as_deref() == turn;
            return same_turn.then_some((earlier, "tool_lifecycle"));
        }
        let index = self.entries.len().checked_sub(1)?;
        let last = &self.entries[index];
        let how = match item {
            Item::AssistantMessage { .. } => "assistant_merge",
            _ => "reasoning_merge",
        };
        // A tool call can have ended after it, in an entry further up.
        let next = last.seq_end + 1 == seq;
        (next && last.turn_id.as_deref() == turn && same_text(&last.item, item))
            .then_some((index, how))
    }
}

/// See [`History::epoch_for`].
pub fn epoch_for(epoch: &str, retirements: usize, rewinds: bool) -> String {
    if rewinds || retirements == 0 {
        epoch.into()
    } else {
        format!("{epoch}.r{retirements}")
    }
}

/// The start of a text on one line.
fn preview(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= PREVIEW {
        return line;
    }
    line.chars().take(PREVIEW - 1).chain(['…']).collect()
}

const PREVIEW: usize = 120;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::timeline::{ToolCall, ToolStatus};

    fn text(text: &str) -> Item {
        Item::AssistantMessage {
            text: text.into(),
            message_id: Some("m".into()),
        }
    }

    fn tool(status: ToolStatus) -> Item {
        Item::from(ToolCall {
            mcp: None,
            call_id: "c".into(),
            agent_message: None,
            name: "Bash".into(),
            status,
            error: None,
            detail: json!({ "type": "shell" }),
            metadata: None,
        })
    }

    fn history(items: Vec<Item>) -> History {
        let mut history = History::new("e".into());
        for item in items {
            history.append("mock", item, Some("t"), "now");
        }
        history
    }

    #[test]
    fn the_provider_s_name_goes_to_the_message_that_it_got() {
        let mut history = History::new("e".into());
        let said = |id: Option<&str>| Item::UserMessage {
            text: "Hi".into(),
            message_id: id.map(Into::into),
            client_message_id: id.map(Into::into),
            images: vec![],
        };
        for id in [Some("a"), None, None] {
            history.append("p", said(id), Some("t"), "now");
        }
        assert!(history.name_message("a", Some("t"), "A", "Hi!").is_some());
        assert!(history.name_message("a", Some("t"), "A", "Hi!").is_none());
        // Nobody knows the ids of the others, but they went in this order.
        for (id, name) in [("b", "B"), ("c", "C")] {
            assert!(history.name_message(id, Some("t"), name, "Hi").is_some());
        }
        assert!(history.name_message("d", Some("t"), "D", "Hi").is_none());
        let names = history.entries().iter().map(|entry| {
            let name = entry.provider_message_id.as_deref();
            (
                name.unwrap_or_default(),
                entry.provider_prompt_text.as_deref(),
            )
        });
        let names: Vec<_> = names.collect();
        assert_eq!(
            names,
            [("A", Some("Hi!")), ("B", Some("Hi")), ("C", Some("Hi"))]
        );
    }

    #[test]
    fn what_a_rewind_took_away_stays_away() {
        let mut history = history(vec![text("a"), tool(ToolStatus::Running), text("b")]);
        let (retirement, left) = history.retire(2);
        assert_eq!((retirement.seq, retirement.retire_from_seq), (4, 2));
        assert_eq!((left.len(), history.entries().len()), (2, 1));
        assert_eq!(history.next_seq(), 5);
        // Its end arrives late, and must not bring it back.
        assert!(history.is_retired(&tool(ToolStatus::Completed), None));
        // The first message of the turn is still there.
        assert!(!history.is_retired(&text("c"), Some("t")));

        // A reader who saw everything hears what went away, and one from later does not.
        let page = history.page(Part::After(3), 0, false);
        assert_eq!(
            (page.retirements, page.entries.len()),
            (vec![retirement], 0)
        );
        assert_eq!(history.page(Part::After(4), 0, false).retirements, []);
        assert_eq!(history.epoch_for(true), "e");
        assert_eq!(history.epoch_for(false), "e.r1");
    }

    #[test]
    fn pieces_of_a_message_become_one_entry() {
        let history = history(vec![text("a"), text("b"), text("c")]);
        let [entry] = history.entries() else {
            panic!("{history:?}")
        };
        assert_eq!(
            (entry.seq_start, entry.seq_end, history.next_seq()),
            (1, 3, 4)
        );
        assert_eq!(
            entry.source_seq_ranges,
            [Range {
                start_seq: 1,
                end_seq: 3
            }]
        );
        assert_eq!(entry.collapsed, ["assistant_merge"]);
        assert_eq!(history.last_message(), Some("abc"));
    }

    #[test]
    fn a_tool_call_ends_in_place_and_splits_the_text_around_it() {
        let items = vec![
            tool(ToolStatus::Running),
            text("a"),
            tool(ToolStatus::Completed),
            text("b"),
        ];
        let history = history(items);
        let [call, before, after] = history.entries() else {
            panic!("{history:?}")
        };
        assert_eq!(call.item, tool(ToolStatus::Completed));
        assert_eq!(call.source_seq_ranges.len(), 2);
        assert_eq!((&before.item, &after.item), (&text("a"), &text("b")));
    }

    #[test]
    fn every_row_belongs_to_exactly_one_entry() {
        let mut items = vec![];
        for _ in 0..5 {
            items.extend([text("a"), tool(ToolStatus::Running), text("b"), text("c")]);
        }
        let history = history(items);
        let mut rows: Vec<u64> = history
            .entries()
            .iter()
            .flat_map(|entry| &entry.source_seq_ranges)
            .flat_map(|range| range.start_seq..=range.end_seq)
            .collect();
        rows.sort_unstable();
        assert_eq!(rows, (1..history.next_seq()).collect::<Vec<_>>());
    }

    #[test]
    fn reading_on_from_any_row_misses_no_row() {
        let mut items = vec![tool(ToolStatus::Running)];
        for _ in 0..4 {
            items.extend([text("a"), text("b"), Item::Reasoning { text: "c".into() }]);
        }
        items.insert(8, tool(ToolStatus::Completed));
        let history = history(items);
        let max = history.next_seq() - 1;
        for limit in 0..5 {
            for start in 0..max {
                let mut seq = start;
                while seq < max {
                    let page = history.page(Part::After(seq), limit, false);
                    let end = page.end_seq.unwrap();
                    for row in seq + 1..=end {
                        let has = |e: &&Entry| {
                            e.source_seq_ranges
                                .iter()
                                .any(|r| r.start_seq <= row && row <= r.end_seq)
                        };
                        assert!(page.entries.iter().any(has), "limit {limit}, row {row}");
                    }
                    assert!(end > seq && page.has_newer == (end < max));
                    seq = end;
                }
            }
        }
        assert!(history.page(Part::After(max), 0, false).entries.is_empty());
    }

    #[test]
    fn the_latest_part_reaches_back_to_a_tool_call_that_ended_in_it() {
        let items = vec![
            text("a"),
            tool(ToolStatus::Running),
            text("b"),
            tool(ToolStatus::Completed),
            text("c"),
        ];
        let history = history(items);
        let page = history.page(Part::Latest, 2, false);
        assert_eq!(
            (page.start_seq, page.entries.len(), page.has_older),
            (Some(2), 3, true)
        );
        let page = history.page(Part::Latest, 1, false);
        assert_eq!((page.start_seq, page.has_older), (Some(5), true));
        let older = history.page(Part::Before(5), 1, false);
        assert_eq!((older.start_seq, older.end_seq), (Some(3), Some(4)));
    }

    #[test]
    fn an_entry_reads_and_writes_the_form_that_paseo_sends() {
        let sent = json!({
            "provider": "mock",
            "item": { "type": "assistant_message", "text": "hi", "messageId": "m" },
            "timestamp": "now", "seqStart": 2, "seqEnd": 3,
            "sourceSeqRanges": [{ "startSeq": 2, "endSeq": 3 }],
            "turnMetrics": [{ "label": "Model", "value": "x" }],
            "turnId": "t", "collapsed": ["assistant_merge"],
        });
        let entry: Entry = serde_json::from_value(sent.clone()).unwrap();
        assert_eq!(serde_json::to_value(entry).unwrap(), sent);
    }

    #[test]
    fn a_turns_facts_go_on_its_last_message_from_the_agent() {
        let user = |text: &str| Item::UserMessage {
            text: text.into(),
            message_id: None,
            client_message_id: None,
            images: vec![],
        };
        let reply = Item::AssistantMessage {
            text: "hi".into(),
            message_id: None,
        };
        let todo = Item::Todo { items: vec![] };
        let place = |items: Vec<Item>| {
            let mut history = History::new("e".into());
            for item in items {
                history.append("p", item, Some("t"), "0");
            }
            history.set_metrics("t", vec![]);
            let mut entries = history.entries().iter();
            entries.position(|entry| entry.turn_metrics.is_some())
        };
        assert_eq!(place(vec![user("a"), reply, todo.clone()]), Some(1));
        assert_eq!(place(vec![user("a"), todo, user("b")]), Some(1));
        assert_eq!(place(vec![user("a")]), None);
    }

    #[test]
    fn whole_turns_are_not_cut_at_either_end() {
        let user = |text: &str| Item::UserMessage {
            text: text.into(),
            message_id: None,
            client_message_id: None,
            images: vec![],
        };
        let mut history = History::new("e".into());
        for (item, turn) in [
            (user("one"), Some("1")),
            (text("a"), Some("1")),
            (user("two"), Some("2")),
            (text("b"), Some("2")),
            (tool(ToolStatus::Completed), Some("2")),
            (user("three"), None),
            (text("c"), None),
        ] {
            history.append("mock", item, turn, "now");
        }
        let range = |part, limit| {
            let page = history.page(part, limit, true);
            (page.start_seq, page.end_seq, page.has_older, page.has_newer)
        };
        assert_eq!(range(Part::Latest, 1), (Some(6), Some(7), true, false));
        assert_eq!(range(Part::Latest, 3), (Some(3), Some(7), true, false));
        assert_eq!(range(Part::Before(5), 1), (Some(3), Some(5), true, true));
        assert_eq!(range(Part::Before(6), 4), (Some(1), Some(5), false, true));
        let prompts = history.prompts();
        assert_eq!(prompts[1], (3, "now", "two".into()));
        assert_eq!(prompts.len(), 3);
    }

    #[test]
    fn a_preview_is_one_short_line() {
        assert_eq!(preview(" a\n\n b "), "a b");
        let long = preview(&"é".repeat(121));
        assert_eq!((long.chars().count(), long.ends_with("é…")), (120, true));
    }
}
