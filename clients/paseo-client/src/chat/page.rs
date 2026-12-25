//! Pages of finished rows, which a client asks for to catch up and to go back.

use std::collections::HashSet;
use std::sync::Arc;

use paseo_protocol::{
    AgentTimelineEntryPayload as Entry, AgentTimelineItemPayload as Item,
    FetchAgentTimelineResponseMessagePayload,
    FetchAgentTimelineResponseMessagePayloadDirection as Direction,
    FetchAgentTimelineResponseMessagePayloadProjection as Projection,
};

use super::reduce::{ItemStep, Lane, Step, What, reduce, reduce_all};
use super::replace::{Reach, replace};
use super::row::{Content, Position, Row, Time};
use super::text::piece;
use super::{Chat, Coverage, Place, Rows, Stretch, finish_thoughts, metrics, prompt, tool_call};

pub type Page = FetchAgentTimelineResponseMessagePayload;

/// What a client knows of the chat when a page comes.
#[derive(Debug, Clone, Copy, Default)]
pub struct PageContext<'a> {
    /// The chat is loaded anew, so the newest page replaces everything.
    pub is_reload: bool,
    /// The prompts that are on their way to the daemon, by the ID that this client gave them.
    pub sending: &'a [String],
    pub running: Running<'a>,
}

/// The turn that goes on right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Running<'a> {
    #[default]
    None,
    /// The daemon did not give it an ID.
    Unnamed,
    Turn(&'a str),
}

/// What came of a page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Taken {
    /// Prompts of this client that the daemon has now.
    pub confirmed: Vec<String>,
    /// The chat is not complete yet. What comes after this place has to be asked for.
    pub missing_after: Option<Place>,
    /// Whether there are older pages. `None` if this page does not say.
    pub has_older: Option<bool>,
    /// The chat had all of it already.
    pub is_known: bool,
}

/// One entry of a page.
struct Unit<'a> {
    entry: &'a Entry,
    time: Time,
    position: Position,
    /// The numbers that it was made of, from and to.
    sources: Vec<(i64, i64)>,
}

impl<'a> Unit<'a> {
    fn new(entry: &'a Entry, epoch: &Arc<str>) -> Self {
        let sources = entry.source_seq_ranges.iter();
        let mut sources: Vec<_> = sources.map(|one| (one.start_seq, one.end_seq)).collect();
        if sources.is_empty() {
            sources.push((entry.seq_start, entry.seq_end));
        }
        Self {
            entry,
            time: Time::parse(&entry.timestamp).unwrap_or_default(),
            position: Position {
                epoch: epoch.clone(),
                start: entry.seq_start,
                seq: entry.seq_end,
            },
            sources,
        }
    }

    fn step(&self) -> Step<'_> {
        Step {
            what: What::Item(ItemStep {
                provider: &self.entry.provider,
                item: &self.entry.item,
                turn: self.entry.turn_id.as_deref().filter(|id| !id.is_empty()),
                // They go on at the end, when all rows are in their place.
                metrics: &[],
            }),
            time: self.time,
            position: Some(&self.position),
            is_live: false,
        }
    }

    fn covers(&self, row: &Row) -> bool {
        row.position_in(&self.position.epoch).is_some_and(|at| {
            let mut sources = self.sources.iter();
            sources.any(|(start, end)| (*start..=*end).contains(&at.seq))
        })
    }
}

enum Plan {
    /// The chat has it all.
    Drop,
    Window,
    Replace {
        goes_on: bool,
    },
    /// Only what comes after this number, if there is one.
    Add {
        after: Option<i64>,
    },
}

impl Chat {
    /// Takes in a page. One with an error changes nothing.
    pub fn take(&mut self, page: &Page, context: PageContext<'_>) -> Taken {
        if page.error.is_some() {
            return Taken::default();
        }
        let before = self.clone();
        for gone in page.retirements.iter().flatten() {
            self.rows
                .retire(&page.epoch, gone.retire_from_seq, gone.seq);
        }
        let epoch = match &before.coverage {
            Some(own) if *own.epoch == *page.epoch => own.epoch.clone(),
            _ => page.epoch.as_str().into(),
        };
        let entries = own_entries(page);
        let units: Vec<_> = entries
            .iter()
            .map(|entry| Unit::new(entry, &epoch))
            .collect();
        let taken = match self.plan(page, context) {
            Plan::Drop => {
                let mut confirmed = confirmed_by(&self.rows, &units);
                confirmed.retain(|id| context.sending.contains(id));
                *self = before;
                return Taken {
                    confirmed,
                    is_known: true,
                    ..Taken::default()
                };
            }
            Plan::Window => self.take_window(page, &units),
            Plan::Replace { goes_on } => self.take_all(page, &epoch, &units, context, goes_on),
            Plan::Add { after } => {
                let is_new = |unit: &Unit<'_>| after.is_none_or(|end| unit.position.seq > end);
                let units: Vec<_> = units.into_iter().filter(is_new).collect();
                if page.direction == Direction::Before {
                    self.add_older(page, &units)
                } else {
                    self.add_newer(page, &epoch, &units)
                }
            }
        };
        self.resume_thought(page, context.running, &before);
        for lane in [&mut self.rows.settled, &mut self.rows.live] {
            metrics::stamp_page(lane, &epoch, &entries);
        }
        if let Some(own) = &mut self.coverage {
            let old = before.coverage.filter(|old| old.epoch == own.epoch);
            let segment = page.active_segment_start_seq.or(own.segment);
            own.segment = segment
                .max(old.and_then(|old| old.segment))
                .filter(|seq| *seq > 0);
        }
        taken
    }

    fn plan(&self, page: &Page, context: PageContext<'_>) -> Plan {
        let is_tail = page.direction == Direction::Tail;
        let is_window = page.merge_window == Some(true);
        let is_same_epoch = (self.coverage.as_ref()).is_some_and(|own| *own.epoch == *page.epoch);
        let replaces = page.reset || is_tail && context.is_reload;
        let resumes = self.coverage.as_ref().filter(|_| is_tail && !replaces);
        let start = page.start_cursor.as_ref().map(|cursor| cursor.seq);
        let latest = page.window.max_seq;
        let resumed = resumes.map(|own| {
            if !is_same_epoch || latest < own.end {
                Plan::Replace { goes_on: false }
            } else if latest == own.end {
                Plan::Drop
            } else if start.is_some_and(|start| start <= own.end + 1) {
                Plan::Add {
                    after: Some(own.end),
                }
            } else {
                Plan::Replace { goes_on: true }
            }
        });
        match resumed {
            _ if is_window => Plan::Window,
            _ if replaces => Plan::Replace {
                goes_on: is_same_epoch || !page.reset,
            },
            Some(plan) => plan,
            None => Plan::Add { after: None },
        }
    }

    fn take_all(
        &mut self,
        page: &Page,
        epoch: &Arc<str>,
        units: &[Unit<'_>],
        context: PageContext<'_>,
        goes_on: bool,
    ) -> Taken {
        let end = page.end_cursor.as_ref().map(|cursor| cursor.seq);
        // Live rows can have gone past a page while it was on its way.
        let is_past = |row: &Arc<Row>| {
            let at = row.position_in(epoch);
            at.is_some_and(|at| end.is_some_and(|end| at.seq > end))
        };
        let is_reload = page.direction == Direction::Tail && context.is_reload && !page.reset;
        let is_overtaken = is_reload && self.rows.live.iter().any(is_past);
        let rows = reduce_all(units.iter().map(Unit::step), None);
        let reach = Reach { epoch, end };
        let confirmed = replace(&mut self.rows, rows, context.sending, goes_on, reach);
        let start = page.start_cursor.as_ref().map(|cursor| cursor.seq);
        self.coverage = start
            .zip(end)
            .map(|(start, end)| Coverage::new(epoch, start, end));
        let place = |seq| Place {
            epoch: epoch.clone(),
            seq,
        };
        Taken {
            confirmed,
            missing_after: end.filter(|_| is_overtaken).map(place),
            has_older: Some(page.has_older),
            is_known: false,
        }
    }

    fn add_newer(&mut self, page: &Page, epoch: &Arc<str>, units: &[Unit<'_>]) -> Taken {
        let has_retirements = page.retirements.as_ref().is_some_and(|all| !all.is_empty());
        let Some((start, end)) = reach_of(page, units) else {
            return Taken::default();
        };
        if units.is_empty() && !has_retirements {
            return Taken::default();
        }
        let old_end = self.coverage.as_ref().map(|own| own.end);
        if let Some(own) = &mut self.coverage {
            let has_cursors = page.start_cursor.is_some() && page.end_cursor.is_some();
            if own.epoch != *epoch || end <= own.end {
                return Taken::default();
            }
            if start > own.end + 1 || !has_cursors && start <= own.end {
                return Taken {
                    missing_after: Some(own.end_place()),
                    ..Taken::default()
                };
            }
            own.end = end;
        } else {
            self.coverage = Some(Coverage::new(epoch, start, end));
        }
        if units.is_empty() {
            return Taken::default();
        }
        let confirmed = confirmed_by(&self.rows, units);
        let joined = join_overlaps(&mut self.rows, units, old_end);
        for (unit, _) in units.iter().zip(joined).filter(|(_, joined)| !joined) {
            self.rows.apply_finished(unit.step());
        }
        finish_thoughts(&mut self.rows.settled);
        Taken {
            confirmed,
            ..Taken::default()
        }
    }

    fn add_older(&mut self, page: &Page, units: &[Unit<'_>]) -> Taken {
        let Some(own) = &mut self.coverage else {
            return Taken::default();
        };
        let Some((start, end)) = reach_of(page, units) else {
            return Taken::default();
        };
        if *own.epoch != *page.epoch || end != own.start - 1 {
            return Taken::default();
        }
        let old = own.clone();
        own.add(Stretch {
            start,
            end,
            has_older: Some(page.has_older),
        });
        let island = old.islands.iter().find(|one| one.start == own.start);
        let has_older = island
            .and_then(|one| one.has_older)
            .unwrap_or(page.has_older);
        let has_older = (own.start != old.start).then_some(has_older);
        if !units.is_empty() {
            let settled = &mut self.rows.settled;
            let taken: HashSet<&str> = settled.iter().map(|row| &*row.id).collect();
            let older = reduce_all(units.iter().map(Unit::step), Some(&taken));
            *settled = put_before(older, std::mem::take(settled), &page.epoch, start, end);
        }
        Taken {
            has_older,
            ..Taken::default()
        }
    }

    /// Puts a page around an old prompt between the rows that are there.
    fn take_window(&mut self, page: &Page, units: &[Unit<'_>]) -> Taken {
        let cursors = page.start_cursor.as_ref().zip(page.end_cursor.as_ref());
        let Some((start, end)) = cursors.map(|(start, end)| (start.seq, end.seq)) else {
            return Taken::default();
        };
        let Some(own) = (self.coverage.as_mut()).filter(|own| *own.epoch == *page.epoch) else {
            return Taken::default();
        };
        let rows = &mut self.rows;
        let joined = join_overlaps(rows, units, Some(own.end));
        let joined_ends: HashSet<i64> = (units.iter().zip(&joined))
            .filter(|(_, joined)| **joined)
            .map(|(unit, _)| unit.position.seq)
            .collect();
        // Something later ends a live thought.
        let ended = |row: &Arc<Row>| {
            let at = row.position_in(&page.epoch);
            row.thought().is_some() && at.is_some_and(|at| at.seq < end)
        };
        if rows.live.last().is_some_and(ended) {
            rows.settle();
        }
        rows.settled.retain(|row| {
            row.position_in(&page.epoch)
                .is_none_or(|at| !(start..=end).contains(&at.seq) || joined_ends.contains(&at.seq))
        });
        let is_live_thought = |unit: &Unit<'_>| {
            matches!(unit.entry.item, Item::Reasoning(_))
                && rows.live.iter().any(|row| {
                    let at = row.position_in(&page.epoch);
                    let is_in = at.is_some_and(|at| {
                        at.start <= unit.position.start && at.seq >= unit.position.seq
                    });
                    row.thought().is_some() && is_in
                })
        };
        let missing = (units.iter().zip(joined))
            .filter(|(unit, joined)| !joined && !is_live_thought(unit))
            .map(|(unit, _)| unit.step());
        let known = rows.settled.iter().chain(&rows.live);
        let taken: HashSet<&str> = known.map(|row| &*row.id).collect();
        let new = reduce_all(missing, Some(&taken));
        let (mut new, confirmed) = put_known_in(rows, new);
        rows.settled.append(&mut new);
        rows.settled
            .sort_by_key(|row| row.position.as_ref().map_or(i64::MAX, |at| at.start));

        let earliest = own.islands.iter().map(|one| one.start).min();
        let earliest = earliest.unwrap_or(own.start).min(own.start);
        own.add(Stretch {
            start,
            end,
            has_older: Some(page.has_older),
        });
        Taken {
            confirmed,
            missing_after: None,
            has_older: (start <= earliest).then_some(page.has_older),
            is_known: false,
        }
    }

    /// A page can end in the middle of a thought. It goes on as a live row then.
    fn resume_thought(&mut self, page: &Page, running: Running<'_>, before: &Self) {
        let is_running = |row: &Row| match running {
            Running::None => false,
            Running::Unnamed => row.turn.is_none(),
            Running::Turn(turn) => row.turn.as_deref() == Some(turn),
        };
        let Some(row) = self
            .rows
            .settled
            .last()
            .filter(|_| self.rows.live.is_empty())
        else {
            return;
        };
        let Some(at) = row
            .position_in(&page.epoch)
            .filter(|_| row.thought().is_some())
        else {
            return;
        };
        let is_latest = at.seq == page.window.max_seq
            && self.coverage.as_ref().is_some_and(|own| own.end == at.seq)
            && page.entries.iter().any(|entry| entry.seq_end == at.seq);
        if !is_running(row) || !is_latest {
            return;
        }
        // If it was there before, it only goes on if it was still coming in.
        let old = before.coverage.as_ref();
        if let Some(old) = old.filter(|old| old.epoch == at.epoch && old.end >= at.seq) {
            let last = before.rows.live.last().or(before.rows.settled.last());
            let was_streaming = last.is_some_and(|last| {
                last.thought().is_some_and(|thought| thought.is_streaming)
                    && is_running(last)
                    && last
                        .position_in(&at.epoch)
                        .is_some_and(|old| old.seq == at.seq)
            });
            if old.end > at.seq || !was_streaming {
                return;
            }
        }
        if let Some(mut row) = self.rows.settled.pop() {
            if let Content::Thought(thought) = &mut Arc::make_mut(&mut row).content {
                thought.is_streaming = true;
            }
            self.rows.live = vec![row];
        }
    }
}

/// Daemons before 0.2.6 also send entries that belong to the next page.
fn own_entries(page: &Page) -> Vec<&Entry> {
    let cursors = page.start_cursor.as_ref().zip(page.end_cursor.as_ref());
    let is_older = page.direction == Direction::Before && page.projection == Projection::Projected;
    let reach = cursors.filter(|_| is_older);
    let is_own = |entry: &&Entry| {
        reach.is_none_or(|(start, end)| (start.seq..=end.seq).contains(&entry.seq_start))
    };
    page.entries.iter().filter(is_own).collect()
}

fn reach_of(page: &Page, units: &[Unit<'_>]) -> Option<(i64, i64)> {
    let start = page.start_cursor.as_ref().map(|cursor| cursor.seq);
    let end = page.end_cursor.as_ref().map(|cursor| cursor.seq);
    let start = start.or_else(|| units.first().map(|unit| unit.position.start))?;
    let end = end.or_else(|| units.last().map(|unit| unit.position.seq))?;
    Some((start, end))
}

/// The prompts of this client that a page confirms.
fn confirmed_by(rows: &Rows, units: &[Unit<'_>]) -> Vec<String> {
    let mut rows = rows.clone();
    let mut confirmed = vec![];
    for unit in units {
        if matches!(unit.entry.item, Item::UserMessage(_)) {
            for id in rows.apply(unit.step()) {
                if !confirmed.contains(&id) {
                    confirmed.push(id);
                }
            }
        }
    }
    confirmed
}

impl Rows {
    /// Adds a finished entry at the end, although a reply can be coming in live.
    fn apply_finished(&mut self, step: Step<'_>) {
        let What::Item(own) = step.what else {
            return;
        };
        if self.live.is_empty() && !matches!(own.item, Item::UserMessage(_)) {
            return reduce(&mut self.settled, step, None);
        }
        if let Item::AssistantMessage(said) = own.item {
            let live = self.live.iter_mut().rfind(|row| row.reply().is_some());
            let id = live
                .as_ref()
                .and_then(|row| row.reply()?.message_id.clone());
            // The live reply is the start of this one.
            if let Some(row) = live
                && row
                    .reply()
                    .is_some_and(|reply| said.text.starts_with(&reply.text))
            {
                let row = Arc::make_mut(row);
                row.time = step.time;
                row.advance(step.position);
                if let Content::Reply(reply) = &mut row.content {
                    reply.text.clone_from(&said.text);
                }
                return;
            }
            if said.message_id.is_some() && said.message_id != id {
                self.settle();
                return reduce(&mut self.live, step, None);
            }
        }
        self.apply(step);
    }
}

/// An entry can start before what the client has and end after it. Then the row that has its start
/// becomes the whole entry. Says for each unit whether that happened.
fn join_overlaps(rows: &mut Rows, units: &[Unit<'_>], end: Option<i64>) -> Vec<bool> {
    let join = |unit: &Unit<'_>| {
        let Some(end) = end else {
            return false;
        };
        match &unit.entry.item {
            Item::AssistantMessage(said) => {
                join_reply(rows, unit, &said.text, said.message_id.as_deref(), end)
            }
            Item::Reasoning(said) => join_thought(rows, unit, &piece(&said.text), end),
            _ => false,
        }
    };
    units.iter().map(join).collect()
}

fn join_reply(
    rows: &mut Rows,
    unit: &Unit<'_>,
    text: &str,
    message_id: Option<&str>,
    known_end: i64,
) -> bool {
    let mut sources = unit.sources.iter();
    let crosses = sources.any(|(start, end)| *start <= known_end && *end > known_end);
    // A prompt that came in between leaves a gap in the numbers of the reply.
    let has_gap = unit.sources.len() > 1
        && message_id.is_some()
        && unit.position.seq > known_end
        && unit.sources.iter().any(|(_, end)| *end <= known_end);
    if !crosses && !has_gap {
        return false;
    }
    let is_it = |row: &Arc<Row>| {
        let Some(reply) = row.reply() else {
            return false;
        };
        match (message_id, reply.message_id.as_deref()) {
            (id, own) if has_gap => id == own && unit.covers(row),
            (Some(id), Some(own)) => id == own,
            _ => text.starts_with(&reply.text),
        }
    };
    let in_live = rows.live.iter().rposition(is_it);
    let in_settled = rows.settled.iter().rposition(is_it);
    let whole = |row: &Arc<Row>| {
        let mut row = Row::clone(row);
        row.time = unit.time;
        row.position = Some(unit.position.clone());
        if let Content::Reply(reply) = &mut row.content {
            reply.text = text.into();
            if let Some(id) = message_id {
                reply.message_id = Some(id.into());
            }
        }
        Arc::new(row)
    };
    match (in_settled, in_live) {
        (Some(index), None) => rows.settled[index] = whole(&rows.settled[index]),
        (Some(index), Some(live)) if has_gap => {
            rows.settled[index] = whole(&rows.settled[index]);
            rows.live.remove(live);
        }
        (settled, Some(live)) => {
            rows.live[live] = whole(&rows.live[live]);
            if let Some(index) = settled.filter(|index| unit.covers(&rows.settled[*index])) {
                rows.settled.remove(index);
            }
        }
        (None, None) => return false,
    }
    true
}

fn join_thought(rows: &mut Rows, unit: &Unit<'_>, text: &str, known_end: i64) -> bool {
    let mut sources = unit.sources.iter();
    if !sources.any(|(start, end)| (*start..=*end).contains(&known_end)) {
        return false;
    }
    let is_part = |row: &Arc<Row>| row.thought().is_some() && unit.covers(row);
    let is_start = |row: &Arc<Row>| {
        let thought = row.thought().filter(|_| row.position.is_none());
        thought.is_some_and(|thought| text.starts_with(&thought.text))
    };
    let Rows { settled, live } = &*rows;
    let first = (settled.iter().find(|row| is_part(row)))
        .or_else(|| live.iter().find(|row| is_part(row)))
        .or_else(|| live.iter().rfind(|row| is_start(row)))
        .or_else(|| settled.iter().rfind(|row| is_start(row)));
    let Some(first) = first.cloned() else {
        return false;
    };
    // A prompt can have split one thought in parts. The first one becomes the whole.
    let whole = |is_settled: bool| {
        let mut row = Row::clone(&first);
        row.time = unit.time;
        row.position = Some(unit.position.clone());
        if let Content::Thought(thought) = &mut row.content {
            thought.text = text.into();
            thought.is_streaming &= !is_settled;
        }
        Arc::new(row)
    };
    for (lane, is_settled) in [(&mut rows.settled, true), (&mut rows.live, false)] {
        lane.retain(|row| Arc::ptr_eq(row, &first) || !is_part(row));
        if let Some(row) = lane.iter_mut().find(|row| Arc::ptr_eq(row, &first)) {
            *row = whole(is_settled);
        }
    }
    true
}

/// Updates the rows that are there already. The rest is new, together with the prompts.
fn put_known_in(rows: &mut Rows, page: Lane) -> (Lane, Vec<String>) {
    let mut new = vec![];
    let mut confirmed = vec![];
    for row in page {
        if row.prompt().is_some() {
            let known = prompt::take(&mut rows.settled, &row)
                .or_else(|| prompt::take(&mut rows.live, &row));
            if known.is_some() {
                confirmed.extend(prompt::client_id(&row));
            }
            new.push(known.unwrap_or(row));
            continue;
        }
        let mut known = rows.settled.iter_mut().chain(&mut rows.live);
        let Some(own) = known.find(|own| is_same_row(own, &row)) else {
            new.push(row);
            continue;
        };
        *own = Arc::new(match &row.content {
            Content::ToolCall(call) => tool_call::merge(own, call, row.time, row.position.as_ref()),
            _ => Row {
                id: own.id.clone(),
                ..Row::clone(&row)
            },
        });
    }
    (new, confirmed)
}

fn is_same_row(own: &Row, new: &Row) -> bool {
    let is_same_text = match (&own.content, &new.content) {
        (Content::Reply(own), Content::Reply(new)) => own == new,
        (Content::Thought(own), Content::Thought(new)) => own.text == new.text,
        _ => return own.is_same_thing(new),
    };
    is_same_text && own.time == new.time
}

fn put_before(older: Lane, rows: Lane, epoch: &str, start: i64, end: i64) -> Lane {
    let mut all = vec![];
    let mut later = vec![];
    for row in rows {
        match row.position_in(epoch).map(|at| at.seq) {
            Some(seq) if seq < start => all.push(row),
            Some(seq) if seq <= end => {}
            _ => later.push(row),
        }
    }
    let mut older: Lane = if later.is_empty() {
        older
    } else {
        let known = |row: Arc<Row>| match row.prompt() {
            Some(_) => prompt::take(&mut later, &row).unwrap_or(row),
            None => row,
        };
        older.into_iter().map(known).collect()
    };
    if let (Some(last), Some(first)) = (older.last(), later.first())
        && let Some(joined) = join(last, first)
    {
        older.pop();
        later[0] = Arc::new(joined);
    }
    all.append(&mut older);
    all.append(&mut later);
    all
}

/// One row can be split over two pages.
fn join(last: &Row, first: &Row) -> Option<Row> {
    if last.is_same_thing(first) {
        return Some(match &first.content {
            Content::ToolCall(call) => tool_call::merge(last, call, first.time, None),
            _ => first.clone(),
        });
    }
    let (last, first_reply) = (last.reply()?, first.reply()?);
    let mut joined = first.clone();
    if let Content::Reply(reply) = &mut joined.content {
        reply.text = format!("{}{}", last.text, first_reply.text);
        if reply.message_id.is_none() {
            reply.message_id.clone_from(&last.message_id);
        }
    }
    Some(joined)
}
