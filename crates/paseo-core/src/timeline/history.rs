//! The conversation as numbered rows. A reader that was away asks for what came after a number,
//! so no number is ever used twice.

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
}

impl History {
    pub fn new(epoch: String) -> Self {
        Self {
            epoch,
            entries: vec![],
            next_seq: 1,
        }
    }

    /// A conversation that was saved. `next_seq` can be past the last entry.
    pub fn restore(epoch: String, entries: Vec<Entry>, next_seq: u64) -> Self {
        Self {
            epoch,
            entries,
            next_seq,
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The number that the next row gets.
    pub fn next_seq(&self) -> u64 {
        self.next_seq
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

    /// At most `limit` entries, or all with 0. The latest part can hold more, because it must
    /// cover every row after its start.
    pub fn page(&self, part: Part, limit: usize) -> Page<'_> {
        let max = self.next_seq - 1;
        let limit = if limit == 0 { usize::MAX } else { limit };
        let count = self.entries.len();
        let empty = |has_older, has_newer| Page {
            entries: vec![],
            start_seq: None,
            end_seq: None,
            has_older,
            has_newer,
        };
        match part {
            _ if count == 0 => empty(false, false),
            Part::Latest => {
                let mut start = count.saturating_sub(limit);
                // An entry further up can have rows between the ones on this page.
                while let Some(up) = (0..start)
                    .find(|&index| self.entries[index].seq_end > self.entries[start].seq_start)
                {
                    start = up;
                }
                Page {
                    entries: self.entries[start..].iter().collect(),
                    start_seq: Some(self.entries[start].seq_start),
                    end_seq: Some(max),
                    has_older: start > 0,
                    has_newer: false,
                }
            }
            Part::After(seq) if seq >= max => empty(true, false),
            Part::After(seq) => {
                let mut pieces: Vec<(Range, usize)> = vec![];
                for (index, entry) in self.entries.iter().enumerate() {
                    let newer = entry
                        .source_seq_ranges
                        .iter()
                        .filter(|range| range.end_seq > seq);
                    pieces.extend(newer.map(|range| (*range, index)));
                }
                pieces.sort_unstable_by_key(|(range, _)| range.start_seq);
                let mut shown = std::collections::BTreeSet::new();
                let mut end = seq;
                for (range, index) in pieces {
                    if shown.len() >= limit && !shown.contains(&index) {
                        break;
                    }
                    shown.insert(index);
                    end = range.end_seq;
                }
                Page {
                    entries: shown
                        .into_iter()
                        .map(|index| &self.entries[index])
                        .collect(),
                    start_seq: Some(seq + 1),
                    end_seq: Some(end),
                    has_older: seq > 0,
                    has_newer: end < max,
                }
            }
            Part::Before(seq) => {
                let end = seq.saturating_sub(1).min(max);
                let after = self.entries.partition_point(|entry| entry.seq_start <= end);
                if after == 0 {
                    return empty(false, true);
                }
                let start = after.saturating_sub(limit);
                Page {
                    entries: self.entries[start..after].iter().collect(),
                    start_seq: Some(self.entries[start].seq_start),
                    end_seq: Some(end),
                    has_older: start > 0,
                    has_newer: end < max,
                }
            }
        }
    }

    fn joins(&self, item: &Item, turn: Option<&str>, seq: u64) -> Option<(usize, &'static str)> {
        if let Item::ToolCall(later) = item {
            let earlier = self.entries.iter().rposition(
                |entry| matches!(&entry.item, Item::ToolCall(call) if call.call_id == later.call_id),
            )?;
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
                    let page = history.page(Part::After(seq), limit);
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
        assert!(history.page(Part::After(max), 0).entries.is_empty());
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
        let page = history.page(Part::Latest, 2);
        assert_eq!(
            (page.start_seq, page.entries.len(), page.has_older),
            (Some(2), 3, true)
        );
        let page = history.page(Part::Latest, 1);
        assert_eq!((page.start_seq, page.has_older), (Some(5), true));
        let older = history.page(Part::Before(5), 1);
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
}
