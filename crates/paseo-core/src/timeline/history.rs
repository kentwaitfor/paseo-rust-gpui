//! The conversation as numbered rows. A reader that was away asks for what came after a number,
//! so no number is ever used twice.
//!
//! Only an outline of the conversation is in memory. The entries lie on a [`Shelf`].

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::ControlFlow;

use serde::{Deserialize, Serialize};

use super::shelf::Kind;
use super::{Item, Outline, Shelf, Unsaved, append_text, same_text};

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
pub struct Page<E = Vec<Entry>> {
    pub entries: E,
    pub start_seq: Option<u64>,
    pub end_seq: Option<u64>,
    pub has_older: bool,
    pub has_newer: bool,
    /// Those with a number in this part. Neighbors with nothing left between them are one.
    pub retirements: Vec<Retirement>,
}

/// Which entries are in a part. It holds until the conversation changes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Places(Vec<std::ops::Range<usize>>);

impl FromIterator<usize> for Places {
    /// Entries next to each other are read together.
    fn from_iter<I: IntoIterator<Item = usize>>(places: I) -> Self {
        let mut runs: Vec<std::ops::Range<usize>> = vec![];
        for index in places {
            match runs.last_mut() {
                Some(run) if run.end == index => run.end += 1,
                _ => runs.push(index..index + 1),
            }
        }
        Self(runs)
    }
}

/// Entries that are read together from a long conversation. More at once take more memory.
const AT_ONCE: usize = 256;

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
#[derive(Debug)]
pub struct History<S = Unsaved> {
    /// Changes when the numbering starts again, so that a reader knows its numbers are old.
    pub epoch: String,
    shelf: S,
    /// Every entry, in order.
    outlines: Vec<Outline>,
    /// The entries that are in memory, by their first row: the last one, and those that the shelf
    /// does not have as they are now.
    held: BTreeMap<u64, Held>,
    next_seq: u64,
    retired: Retired,
    /// The number of the last move to another provider, or 0. What came before it belongs to
    /// conversations that the provider does not know.
    segment_start: u64,
}

#[derive(Debug)]
struct Held {
    entry: Entry,
    state: State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// The shelf does not have it yet.
    Changed,
    Shelved,
    /// The shelf missed a change, so only memory has it as it is.
    Lost,
}

impl History {
    /// A conversation that nobody saves.
    pub fn new(epoch: String) -> Self {
        Self::on(Unsaved, epoch)
    }
}

impl<S: Shelf> History<S> {
    /// A new conversation, whose entries will lie on this shelf.
    pub fn on(shelf: S, epoch: String) -> Self {
        Self::restore(shelf, epoch, vec![], 1, Retired::default())
    }

    /// A conversation that was saved. `next_seq` can be past the last entry.
    pub fn restore(
        shelf: S,
        epoch: String,
        mut outlines: Vec<Outline>,
        next_seq: u64,
        retired: Retired,
    ) -> Self {
        for index in 1..outlines.len() {
            let (before, rest) = outlines.split_at_mut(index);
            share_turn(before, &mut rest[0]);
        }
        let moves = outlines.iter().rfind(|entry| entry.kind == Kind::Move);
        Self {
            segment_start: moves.map_or(0, |entry| entry.seq_start),
            epoch,
            shelf,
            outlines,
            held: BTreeMap::new(),
            next_seq,
            retired,
        }
    }

    pub fn shelf_mut(&mut self) -> &mut S {
        &mut self.shelf
    }

    /// The shelf has the entry that begins here as it is now, or it missed a change of it.
    pub fn shelved(&mut self, seq_start: u64, has_it: bool) {
        let last = self.outlines.last().map(|entry| entry.seq_start);
        let Some(held) = self.held.get_mut(&seq_start) else {
            return;
        };
        held.state = match held.state {
            State::Lost => State::Lost,
            _ if has_it => State::Shelved,
            _ => State::Lost,
        };
        // The next piece of a message joins the last entry.
        if held.state == State::Shelved && last != Some(seq_start) {
            self.held.remove(&seq_start);
        }
    }

    /// Whether the shelf has everything as it is now. Then it can be read from there again.
    pub fn is_shelved(&self) -> bool {
        self.held.values().all(|held| held.state == State::Shelved)
    }

    /// How many entries it has.
    pub fn len(&self) -> usize {
        self.outlines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.outlines.is_empty()
    }

    /// The whole conversation.
    pub fn entries(&self) -> Result<Vec<Entry>, S::Error> {
        self.read(0..self.len())
    }

    /// The last entries.
    pub fn latest(&self, count: usize) -> Result<Vec<Entry>, S::Error> {
        self.read(self.len().saturating_sub(count)..self.len())
    }

    /// The messages of the user and the agent that go on after this row.
    pub fn messages_after(&self, seq: u64) -> Result<Vec<Entry>, S::Error> {
        self.select(|entry| {
            matches!(entry.kind, Kind::User(_) | Kind::Assistant) && entry.seq_end > seq
        })
    }

    /// The first entry for which `read` has an answer, and that answer.
    pub fn find_map<T>(
        &self,
        mut read: impl FnMut(&Entry) -> Option<T>,
    ) -> Result<Option<T>, S::Error> {
        for start in (0..self.len()).step_by(AT_ONCE) {
            let entries = self.read(start..self.len().min(start + AT_ONCE))?;
            if let Some(found) = entries.iter().find_map(&mut read) {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    pub(super) fn outlines(&self) -> &[Outline] {
        &self.outlines
    }

    /// The entries whose outline is wanted, in order.
    pub(super) fn select(&self, wanted: impl Fn(&Outline) -> bool) -> Result<Vec<Entry>, S::Error> {
        let places = (0..self.len()).filter(|&index| wanted(&self.outlines[index]));
        self.read_all(&places.collect())
    }

    fn read_all(&self, places: &Places) -> Result<Vec<Entry>, S::Error> {
        let mut entries = vec![];
        self.read_places(places, |some| {
            entries.extend(some);
            ControlFlow::Continue(())
        })?;
        Ok(entries)
    }

    pub(super) fn read_one(&self, index: usize) -> Result<Option<Entry>, S::Error> {
        Ok(self.read(index..index + 1)?.pop())
    }

    fn read(&self, places: std::ops::Range<usize>) -> Result<Vec<Entry>, S::Error> {
        let outlines = &self.outlines[places];
        let is_away = |entry: &&Outline| !self.held.contains_key(&entry.seq_start);
        let first = outlines.iter().find(is_away);
        let last = outlines.iter().rfind(is_away);
        let shelved = match (first, last) {
            (Some(first), Some(last)) => self.shelf.read(first.seq_start, last.seq_start)?,
            _ => vec![],
        };
        let mut shelved = shelved.into_iter().peekable();
        let mut entries = Vec::with_capacity(outlines.len());
        for Outline { seq_start, .. } in outlines {
            while shelved
                .next_if(|entry| entry.seq_start < *seq_start)
                .is_some()
            {}
            match self.held.get(seq_start) {
                Some(held) => entries.push(held.entry.clone()),
                None => entries.extend(shelved.next_if(|entry| entry.seq_start == *seq_start)),
            }
        }
        Ok(entries)
    }

    /// Takes an entry into memory to change it.
    fn hold(&mut self, index: usize) -> Result<Option<&mut Held>, S::Error> {
        let seq = self.outlines[index].seq_start;
        if !self.held.contains_key(&seq) {
            let Some(entry) = self.read_one(index)? else {
                return Ok(None);
            };
            let state = State::Shelved;
            self.held.insert(seq, Held { entry, state });
        }
        Ok(self.held.get_mut(&seq))
    }

    /// Changes an entry without a new row. `None` if `change` says that it did nothing.
    fn change(
        &mut self,
        index: usize,
        change: impl FnOnce(&mut Entry) -> bool,
    ) -> Result<Option<&Entry>, S::Error> {
        let is_last = index + 1 == self.len();
        let seq = self.outlines[index].seq_start;
        let changed = match self.hold(index)? {
            Some(held) => {
                let changed = change(&mut held.entry);
                if changed && held.state == State::Shelved {
                    held.state = State::Changed;
                }
                changed
            }
            None => false,
        };
        if !changed {
            let is_shelved = |held: &Held| held.state == State::Shelved;
            if !is_last && self.held.get(&seq).is_some_and(is_shelved) {
                self.held.remove(&seq);
            }
            return Ok(None);
        }
        Ok(self.held.get(&seq).map(|held| &held.entry))
    }

    /// The number that the next row gets.
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// The number of the last move to another provider, or 0.
    pub fn segment_start(&self) -> u64 {
        self.segment_start
    }

    /// The last move to another provider.
    pub(super) fn last_move(&self) -> Result<Option<Entry>, S::Error> {
        if self.segment_start == 0 {
            return Ok(None);
        }
        self.read_one(self.first_from(self.segment_start))
    }

    /// The entries since the last move to another provider.
    fn segment(&self) -> &[Outline] {
        &self.outlines[self.first_from(self.segment_start + 1)..]
    }

    /// Whether the agent moved to its provider and the user said nothing since.
    pub fn is_segment_empty(&self) -> bool {
        self.segment_start > 0 && !self.segment().iter().any(Outline::is_message)
    }

    /// Whether the agent moved to its provider, and the provider has heard nothing yet.
    pub fn is_new_to_provider(&self) -> Result<bool, S::Error> {
        if self.segment_start == 0 {
            return Ok(false);
        }
        for index in self.first_from(self.segment_start + 1)..self.len() {
            if self.outlines[index].is_message()
                && let Some(entry) = self.read_one(index)?
                && (!entry.rejected || entry.provider_message_id.is_some())
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The user's messages that the agent's provider got.
    pub(super) fn messages(&self) -> Result<Vec<Entry>, S::Error> {
        let start = self.segment_start;
        self.select(|entry| entry.is_message() && entry.seq_start > start)
    }

    /// The tool calls of the agent's provider that did not end.
    pub fn open_calls(&self) -> Result<Vec<Entry>, S::Error> {
        let start = self.segment_start;
        self.select(|entry| {
            matches!(entry.kind, Kind::Call { runs: true, .. }) && entry.seq_start > start
        })
    }

    /// Notes that the provider did not take the messages of a turn. Returns their entries.
    pub fn reject(&mut self, turn: &str) -> Result<Vec<Entry>, S::Error> {
        let mut rejected = vec![];
        for index in 0..self.len() {
            let entry = &self.outlines[index];
            if !entry.is_message() || !entry.is_of(turn) {
                continue;
            }
            let reject = |entry: &mut Entry| !std::mem::replace(&mut entry.rejected, true);
            rejected.extend(self.change(index, reject)?.cloned());
        }
        Ok(rejected)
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
    pub fn retire(&mut self, from: u64) -> Result<(Retirement, Vec<Entry>), S::Error> {
        let first = self.first_from(from);
        let left = self.read(first..self.len())?;
        let retirement = Retirement {
            seq: self.next_seq,
            retire_from_seq: from,
        };
        self.next_seq += 1;
        self.outlines.truncate(first);
        self.held.split_off(&from);
        let kept = self.outlines.iter();
        let kept: HashSet<_> = kept.filter_map(|entry| entry.turn.as_deref()).collect();
        for entry in &left {
            if let Item::ToolCall(call) = &entry.item {
                self.retired.tool_calls.insert(call.call_id.clone());
            }
            if let Some(turn) = &entry.turn_id
                && !kept.contains(&**turn)
            {
                self.retired.turns.insert(turn.clone());
            }
        }
        self.retired.retirements.push(retirement);
        Ok((retirement, left))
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
    ) -> Result<Option<&Entry>, S::Error> {
        let known = self
            .outlines
            .iter()
            .rposition(|entry| matches!(&entry.kind, Kind::User(Some(id)) if **id == *message));
        let place = match (known, turn) {
            (Some(known), _) => Some(known),
            (None, Some(turn)) => self.nameless(turn)?,
            (None, None) => None,
        };
        let Some(place) = place else {
            return Ok(None);
        };
        let (name, text) = (Some(name.to_owned()), Some(text.to_owned()));
        self.change(place, |entry| {
            if (&entry.provider_message_id, &entry.provider_prompt_text) == (&name, &text) {
                return false;
            }
            (entry.provider_message_id, entry.provider_prompt_text) = (name, text);
            true
        })
    }

    /// The first message of a turn that has neither an id from the client nor a name.
    fn nameless(&self, turn: &str) -> Result<Option<usize>, S::Error> {
        for (index, entry) in self.outlines.iter().enumerate() {
            if entry.kind == Kind::User(None)
                && entry.is_of(turn)
                && let Some(entry) = self.read_one(index)?
                && entry.provider_message_id.is_none()
            {
                return Ok(Some(index));
            }
        }
        Ok(None)
    }

    /// The first entry that begins at this number or later.
    fn first_from(&self, seq: u64) -> usize {
        self.outlines.partition_point(|entry| entry.seq_start < seq)
    }

    /// The retirements in a part of the conversation.
    fn retirements_in(&self, start: u64, end: u64) -> Vec<Retirement> {
        let mut found: Vec<Retirement> = vec![];
        let all = self.retired.retirements.iter();
        for next in all.filter(|retirement| (start..=end).contains(&retirement.seq)) {
            let last = found.last_mut().filter(|last| {
                let between = self.outlines.get(self.first_from(last.seq));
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
    ) -> Result<Appended<'_>, S::Error> {
        let seq = self.next_seq;
        let joins = self.joins(&item, turn, seq)?;
        self.next_seq += 1;
        if item.is_move() {
            // Another provider can use the same names for its turns and tool calls.
            self.segment_start = seq;
            self.retired.turns.clear();
            self.retired.tool_calls.clear();
        }
        let row = Range {
            start_seq: seq,
            end_seq: seq,
        };
        let start = joins.map_or(seq, |(index, _)| self.outlines[index].seq_start);
        if let Some((index, how)) = joins
            && let Some(Held { entry, state }) = self.held.get_mut(&start)
        {
            match (&mut entry.item, item) {
                (Item::ToolCall(call), Item::ToolCall(later)) => call.update(*later),
                (text, later) => append_text(text, &later),
            }
            entry.timestamp = now.into();
            entry.seq_end = seq;
            match entry.source_seq_ranges.last_mut() {
                Some(last) if last.end_seq + 1 == seq => last.end_seq = seq,
                _ => entry.source_seq_ranges.push(row),
            }
            if !entry.collapsed.iter().any(|known| known == how) {
                entry.collapsed.push(how.into());
            }
            if *state == State::Shelved {
                *state = State::Changed;
            }
            let turn = self.outlines[index].turn.take();
            self.outlines[index] = Outline::of(entry);
            self.outlines[index].turn = turn;
        } else {
            let prompt = match &item {
                Item::UserMessage {
                    text,
                    client_message_id: Some(_),
                    ..
                } => Some(text.clone()),
                _ => None,
            };
            let entry = Entry {
                provider: provider.into(),
                item,
                timestamp: now.into(),
                seq_start: seq,
                seq_end: seq,
                source_seq_ranges: vec![row],
                turn_metrics: None,
                turn_id: turn.map(Into::into),
                collapsed: vec![],
                provider_message_id: None,
                provider_prompt_text: prompt,
                rejected: false,
            };
            // Nothing joins the entry that was the last one, unless it is a tool call.
            if let Some(before) = self.outlines.last().map(|entry| entry.seq_start)
                && self
                    .held
                    .get(&before)
                    .is_some_and(|held| held.state == State::Shelved)
            {
                self.held.remove(&before);
            }
            let mut outline = Outline::of(&entry);
            share_turn(&self.outlines, &mut outline);
            self.outlines.push(outline);
            let state = State::Changed;
            self.held.insert(seq, Held { entry, state });
        }
        Ok(Appended {
            seq,
            entry: &self.held[&start].entry,
            joined: joins.is_some(),
        })
    }

    /// Puts a turn's facts on its last message from the agent. Without one, they go on its last row
    /// that is not the user's. Returns the entry that has them now.
    pub fn set_metrics(
        &mut self,
        turn: &str,
        metrics: Vec<Metric>,
    ) -> Result<Option<&Entry>, S::Error> {
        let mut footer = None;
        for (index, entry) in self.outlines.iter().enumerate().rev() {
            if !entry.is_of(turn) {
                continue;
            }
            match entry.kind {
                Kind::Assistant => {
                    footer = Some(index);
                    break;
                }
                Kind::User(_) => {}
                _ if footer.is_none() => footer = Some(index),
                _ => {}
            }
        }
        let Some(footer) = footer else {
            return Ok(None);
        };
        self.change(footer, |entry| {
            entry.turn_metrics = Some(metrics);
            true
        })
    }

    /// The text of the agent's last message.
    pub fn last_message(&self) -> Result<Option<String>, S::Error> {
        self.last_text(|_| true)
    }

    /// The text of the agent's last message in this turn.
    pub fn last_message_of(&self, turn: &str) -> Result<Option<String>, S::Error> {
        self.last_text(|entry| entry.is_of(turn))
    }

    fn last_text(&self, wanted: impl Fn(&Outline) -> bool) -> Result<Option<String>, S::Error> {
        let is_it = |entry: &Outline| entry.kind == Kind::Assistant && wanted(entry);
        let Some(place) = self.outlines.iter().rposition(is_it) else {
            return Ok(None);
        };
        Ok(self.read_one(place)?.and_then(|entry| match entry.item {
            Item::AssistantMessage { text, .. } => Some(text),
            _ => None,
        }))
    }

    /// The user's messages with their numbers and times, for a list to jump from.
    pub fn prompts(&self) -> Result<Vec<(u64, String, String)>, S::Error> {
        let prompts = self.select(Outline::is_message)?.into_iter();
        let prompt = |entry: Entry| match &entry.item {
            Item::UserMessage { text, .. } => {
                let shown = preview(text);
                Some((entry.seq_start, entry.timestamp, shown))
            }
            _ => None,
        };
        Ok(prompts.filter_map(prompt).collect())
    }

    /// At most `limit` entries, or all with 0. The latest part can hold more, because it must
    /// cover every row after its start.
    ///
    /// With `whole_turns` the latest and earlier parts hold more, so that they do not begin or end
    /// in the middle of a turn.
    pub fn page(&self, part: Part, limit: usize, whole_turns: bool) -> Result<Page, S::Error> {
        let page = self.find_page(part, limit, whole_turns);
        Ok(Page {
            entries: self.read_all(&page.entries)?,
            start_seq: page.start_seq,
            end_seq: page.end_seq,
            has_older: page.has_older,
            has_newer: page.has_newer,
            retirements: page.retirements,
        })
    }

    /// Gives the entries of a part to `take`, a few at a time and in order, until it breaks off.
    pub fn read_places(
        &self,
        places: &Places,
        mut take: impl FnMut(Vec<Entry>) -> ControlFlow<()>,
    ) -> Result<(), S::Error> {
        for run in &places.0 {
            for start in run.clone().step_by(AT_ONCE) {
                if take(self.read(start..run.end.min(start + AT_ONCE))?).is_break() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Like [`History::page`], without reading the entries.
    pub fn find_page(&self, part: Part, limit: usize, whole_turns: bool) -> Page<Places> {
        let max = self.next_seq - 1;
        let limit = if limit == 0 { usize::MAX } else { limit };
        let count = self.outlines.len();
        let empty = |has_older, has_newer| Page {
            entries: Places::default(),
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
                let start_seq = self.outlines[start].seq_start;
                Page {
                    entries: (start..count).collect(),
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
                    entries: shown.into_iter().collect(),
                    start_seq: Some(seq + 1),
                    end_seq: Some(end),
                    has_older: seq > 0,
                    has_newer: end < max,
                    retirements: self.retirements_in(seq + 1, end),
                }
            }
            Part::Before(seq) => {
                let end = seq.saturating_sub(1).min(max);
                let mut after = self
                    .outlines
                    .partition_point(|entry| entry.seq_start <= end);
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
                        .outlines
                        .get(after)
                        .map_or(max, |next| next.seq_start - 1);
                }
                let start_seq = self.outlines[start].seq_start;
                Page {
                    entries: (start..after).collect(),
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
        for (index, entry) in self.outlines.iter().enumerate() {
            let newer = entry.ranges().filter(|range| range.end_seq > seq);
            pieces.extend(newer.map(|range| (range, index)));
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
            (0..start).find(|&index| self.outlines[index].seq_end > self.outlines[start].seq_start)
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
        let (before, entry) = (&self.outlines[index - 1], &self.outlines[index]);
        match (&before.turn, &entry.turn) {
            (Some(before), Some(turn)) => before == turn,
            _ => !entry.begins_turn,
        }
    }

    /// The latest entry of a tool call of the agent's provider.
    fn tool_call(&self, id: &str) -> Option<usize> {
        let place = self.segment().iter().rposition(|entry| entry.is_call(id))?;
        Some(self.len() - self.segment().len() + place)
    }

    /// The entry that a new row becomes a part of, and how. That entry is in memory then.
    fn joins(
        &mut self,
        item: &Item,
        turn: Option<&str>,
        seq: u64,
    ) -> Result<Option<(usize, &'static str)>, S::Error> {
        if let Item::ToolCall(later) = item {
            let earlier = self.tool_call(&later.call_id);
            let Some(earlier) =
                earlier.filter(|&index| self.outlines[index].turn.as_deref() == turn)
            else {
                return Ok(None);
            };
            let is_there = self.hold(earlier)?.is_some();
            return Ok(is_there.then_some((earlier, "tool_lifecycle")));
        }
        let how = match item {
            Item::AssistantMessage { .. } => "assistant_merge",
            _ => "reasoning_merge",
        };
        // A tool call can have ended after it, in an entry further up.
        let is_next = |last: &Outline| last.seq_end + 1 == seq && last.turn.as_deref() == turn;
        let is_text = |last: &Outline| matches!(last.kind, Kind::Assistant | Kind::Reasoning);
        if !self
            .outlines
            .last()
            .is_some_and(|last| is_next(last) && is_text(last))
        {
            return Ok(None);
        }
        let index = self.len() - 1;
        let last = self.hold(index)?;
        let same = last.is_some_and(|last| same_text(&last.entry.item, item));
        Ok(same.then_some((index, how)))
    }
}

/// Entries of one turn share its name, because there can be very many of them.
fn share_turn(before: &[Outline], entry: &mut Outline) {
    if let Some(last) = before.last()
        && last.turn == entry.turn
    {
        entry.turn.clone_from(&last.turn);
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
    use std::cell::RefCell;
    use std::convert::Infallible;
    use std::rc::Rc;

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
            history.append("mock", item, Some("t"), "now").unwrap();
        }
        history
    }

    /// Stands in for a database.
    #[derive(Clone, Default)]
    struct Drawer(Rc<RefCell<BTreeMap<u64, Entry>>>);

    impl Shelf for Drawer {
        type Error = Infallible;

        fn read(&self, first: u64, last: u64) -> Result<Vec<Entry>, Infallible> {
            let entries = self.0.borrow();
            Ok(entries
                .range(first..=last)
                .map(|(_, one)| one.clone())
                .collect())
        }
    }

    /// Two copies of one conversation: all of it in memory, and with a drawer for the entries.
    struct Twins {
        whole: History,
        saved: History<Drawer>,
        drawer: Drawer,
        /// The state of a simple random generator, the same in each run.
        dice: u64,
    }

    impl Twins {
        fn throw(&mut self, sides: u64) -> u64 {
            self.dice = self
                .dice
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963);
            (self.dice >> 33) % sides
        }

        fn save(&mut self, entry: Entry) {
            let seq = entry.seq_start;
            // Now and then the disk fails.
            let works = self.throw(20) > 0;
            if works {
                self.drawer.0.borrow_mut().insert(seq, entry);
            }
            self.saved.shelved(seq, works);
        }

        fn step(&mut self) {
            let turn = format!("t{}", self.whole.next_seq() / 9);
            let turn = (self.throw(6) > 0).then_some(&*turn);
            let number = self.throw(4);
            let item = match self.throw(12) {
                0 | 1 => Item::UserMessage {
                    text: "u".into(),
                    message_id: Some(format!("m{number}")),
                    client_message_id: (number > 1).then(|| format!("m{number}")),
                    images: vec![],
                },
                2..5 => text(&number.to_string()),
                5 => Item::Reasoning { text: "r".into() },
                6..10 => {
                    let Item::ToolCall(mut call) = tool(match number {
                        0 => ToolStatus::Completed,
                        _ => ToolStatus::Running,
                    }) else {
                        unreachable!()
                    };
                    call.call_id = format!("c{number}");
                    Item::ToolCall(call)
                }
                _ => return self.change(turn, number),
            };
            assert_eq!(
                self.whole.is_retired(&item, turn),
                self.saved.is_retired(&item, turn)
            );
            let one = self.whole.append("p", item.clone(), turn, "now").unwrap();
            let two = self.saved.append("p", item, turn, "now").unwrap();
            assert_eq!(one, two);
            let entry = two.entry.clone();
            self.save(entry);
        }

        fn change(&mut self, turn: Option<&str>, number: u64) {
            let of = turn.unwrap_or("t0");
            let changed = match self.throw(5) {
                0 | 1 => {
                    let facts = vec![Metric::new("n", number.to_string())];
                    let one = self.whole.set_metrics(of, facts.clone()).unwrap().cloned();
                    let two = self.saved.set_metrics(of, facts).unwrap().cloned();
                    assert_eq!(one, two);
                    Vec::from_iter(two)
                }
                2 => {
                    let (id, name) = (format!("m{number}"), format!("n{number}"));
                    let one = self.whole.name_message(&id, turn, &name, "N").unwrap();
                    let two = self.saved.name_message(&id, turn, &name, "N").unwrap();
                    assert_eq!(one, two);
                    Vec::from_iter(two.cloned())
                }
                3 => {
                    let two = self.saved.reject(of).unwrap();
                    assert_eq!(self.whole.reject(of).unwrap(), two);
                    two
                }
                _ => {
                    let from = self.whole.next_seq().saturating_sub(number * 3).max(1);
                    let two = self.saved.retire(from).unwrap();
                    assert_eq!(self.whole.retire(from).unwrap(), two);
                    self.drawer.0.borrow_mut().split_off(&from);
                    vec![]
                }
            };
            for entry in changed {
                self.save(entry);
            }
        }

        fn compare(&self) {
            let (one, two) = (&self.whole, &self.saved);
            assert_eq!(one.outlines, two.outlines);
            assert_eq!(one.retired, two.retired);
            assert_eq!(one.entries(), two.entries());
            assert_eq!(one.prompts(), two.prompts());
            assert_eq!(one.last_message(), two.last_message());
            let max = one.next_seq();
            let parts = (0..=max).flat_map(|seq| [Part::After(seq), Part::Before(seq)]);
            for part in parts.chain([Part::Latest]) {
                for limit in [0, 1, 3, 10] {
                    for whole_turns in [false, true] {
                        let asked = |it: Result<Page, Infallible>| it.unwrap();
                        assert_eq!(
                            asked(one.page(part, limit, whole_turns)),
                            asked(two.page(part, limit, whole_turns)),
                            "{part:?}, {limit}, {whole_turns}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_saved_conversation_reads_like_one_that_is_all_in_memory() {
        for dice in 0..40 {
            let drawer = Drawer::default();
            let mut twins = Twins {
                whole: History::new("e".into()),
                saved: History::on(drawer.clone(), "e".into()),
                drawer,
                dice,
            };
            for _ in 0..60 {
                twins.step();
            }
            twins.compare();
        }
    }

    #[test]
    fn only_the_last_entry_of_a_saved_conversation_stays_in_memory() {
        let drawer = Drawer::default();
        let mut history = History::on(drawer.clone(), "e".into());
        let call = |status| tool(status);
        let mut items = vec![call(ToolStatus::Running)];
        items.extend((0..50).flat_map(|_| [text("a"), Item::Reasoning { text: "b".into() }]));
        items.push(call(ToolStatus::Completed));
        for item in items {
            let added = history.append("p", item, Some("t"), "now").unwrap();
            let (seq, entry) = (added.entry.seq_start, added.entry.clone());
            drawer.0.borrow_mut().insert(seq, entry);
            history.shelved(seq, true);
            assert_eq!(
                history.held.len(),
                1,
                "after row {}",
                history.next_seq() - 1
            );
        }
        let facts = vec![Metric::new("Model", "x")];
        let entry = history.set_metrics("t", facts).unwrap().unwrap().clone();
        assert_eq!(history.held.len(), 2, "it is not saved yet");
        assert!(!history.is_shelved());
        history.shelved(entry.seq_start, true);
        assert_eq!(history.held.len(), 1);
        assert!(history.is_shelved());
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
            history.append("p", said(id), Some("t"), "now").unwrap();
        }
        assert!(
            history
                .name_message("a", Some("t"), "A", "Hi!")
                .unwrap()
                .is_some()
        );
        assert!(
            history
                .name_message("a", Some("t"), "A", "Hi!")
                .unwrap()
                .is_none()
        );
        // Nobody knows the ids of the others, but they went in this order.
        for (id, name) in [("b", "B"), ("c", "C")] {
            assert!(
                history
                    .name_message(id, Some("t"), name, "Hi")
                    .unwrap()
                    .is_some()
            );
        }
        assert!(
            history
                .name_message("d", Some("t"), "D", "Hi")
                .unwrap()
                .is_none()
        );
        let entries = history.entries().unwrap();
        let names = entries.iter().map(|entry| {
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
        let (retirement, left) = history.retire(2).unwrap();
        assert_eq!((retirement.seq, retirement.retire_from_seq), (4, 2));
        assert_eq!((left.len(), history.len()), (2, 1));
        assert_eq!(history.next_seq(), 5);
        // Its end arrives late, and must not bring it back.
        assert!(history.is_retired(&tool(ToolStatus::Completed), None));
        // The first message of the turn is still there.
        assert!(!history.is_retired(&text("c"), Some("t")));

        // A reader who saw everything hears what went away, and one from later does not.
        let page = history.page(Part::After(3), 0, false).unwrap();
        assert_eq!(
            (page.retirements, page.entries.len()),
            (vec![retirement], 0)
        );
        assert_eq!(
            history.page(Part::After(4), 0, false).unwrap().retirements,
            []
        );
        assert_eq!(history.epoch_for(true), "e");
        assert_eq!(history.epoch_for(false), "e.r1");
    }

    #[test]
    fn pieces_of_a_message_become_one_entry() {
        let history = history(vec![text("a"), text("b"), text("c")]);
        let [entry] = &history.entries().unwrap()[..] else {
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
        assert_eq!(history.last_message().unwrap().as_deref(), Some("abc"));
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
        let [call, before, after] = &history.entries().unwrap()[..] else {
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
        let entries = history.entries().unwrap();
        let mut rows: Vec<u64> = entries
            .iter()
            .flat_map(|entry| &entry.source_seq_ranges)
            .flat_map(|range| range.start_seq..=range.end_seq)
            .collect();
        rows.sort_unstable();
        assert_eq!(rows, (1..history.next_seq()).collect::<Vec<_>>());
    }

    #[test]
    fn a_long_part_comes_a_few_entries_at_a_time() {
        let mut history = History::new("e".into());
        for number in 0..AT_ONCE * 2 + 9 {
            let item = Item::UserMessage {
                text: number.to_string(),
                message_id: None,
                client_message_id: None,
                images: vec![],
            };
            history.append("mock", item, None, "t").unwrap();
        }
        let found = history.find_page(Part::Before(AT_ONCE as u64 * 2 + 5), 0, false);
        let mut sizes = vec![];
        let mut entries = vec![];
        history
            .read_places(&found.entries, |some| {
                sizes.push(some.len());
                entries.extend(some);
                ControlFlow::Continue(())
            })
            .unwrap();
        assert_eq!(sizes, [AT_ONCE, AT_ONCE, 4]);
        assert_eq!(entries, history.entries().unwrap()[..AT_ONCE * 2 + 4]);

        let mut calls = 0;
        let stop = |_| {
            calls += 1;
            ControlFlow::Break(())
        };
        history.read_places(&found.entries, stop).unwrap();
        assert_eq!(calls, 1);

        let places: Places = [1, 2, 3, 7, 9, 10].into_iter().collect();
        assert_eq!(places, Places(vec![1..4, 7..8, 9..11]));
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
                    let page = history.page(Part::After(seq), limit, false).unwrap();
                    let end = page.end_seq.unwrap();
                    for row in seq + 1..=end {
                        let has = |e: &Entry| {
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
        assert!(
            history
                .page(Part::After(max), 0, false)
                .unwrap()
                .entries
                .is_empty()
        );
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
        let page = history.page(Part::Latest, 2, false).unwrap();
        assert_eq!(
            (page.start_seq, page.entries.len(), page.has_older),
            (Some(2), 3, true)
        );
        let page = history.page(Part::Latest, 1, false).unwrap();
        assert_eq!((page.start_seq, page.has_older), (Some(5), true));
        let older = history.page(Part::Before(5), 1, false).unwrap();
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
                history.append("p", item, Some("t"), "0").unwrap();
            }
            history.set_metrics("t", vec![]).unwrap();
            let mut entries = history.entries().unwrap().into_iter();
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
            history.append("mock", item, turn, "now").unwrap();
        }
        let range = |part, limit| {
            let page = history.page(part, limit, true).unwrap();
            (page.start_seq, page.end_seq, page.has_older, page.has_newer)
        };
        assert_eq!(range(Part::Latest, 1), (Some(6), Some(7), true, false));
        assert_eq!(range(Part::Latest, 3), (Some(3), Some(7), true, false));
        assert_eq!(range(Part::Before(5), 1), (Some(3), Some(5), true, true));
        assert_eq!(range(Part::Before(6), 4), (Some(1), Some(5), false, true));
        let prompts = history.prompts().unwrap();
        assert_eq!(prompts[1], (3, "now".into(), "two".into()));
        assert_eq!(prompts.len(), 3);
    }

    #[test]
    fn a_preview_is_one_short_line() {
        assert_eq!(preview(" a\n\n b "), "a b");
        let long = preview(&"é".repeat(121));
        assert_eq!((long.chars().count(), long.ends_with("é…")), (120, true));
    }
}
