//! Makes rows of what happens in a chat.

use std::collections::HashSet;
use std::sync::Arc;

use paseo_protocol::{
    AgentMetric, AgentTimelineItemPayload as Item, AgentTimelineItemPayloadCompaction,
    AgentTimelineItemPayloadCompactionStatus as CompactionStatus,
    AgentTimelineItemPayloadCompactionTrigger as Trigger,
    AgentTimelineItemPayloadNotificationLevel, AgentTimelineItemPayloadPlugin,
    AgentTimelineItemPayloadProviderSwitch,
};

use super::row::{
    Compaction, Content, Level, Notice, Plugin, Position, ProviderSwitch, Reply, Row, Switched,
    Thought, Time,
};
use super::text::{base36, has_content, hash, piece, trim};
use super::{finish_thoughts, metrics, prompt, tasks, tool_call};

/// The rows of one part of a chat.
pub(super) type Lane = Vec<Arc<Row>>;

/// Something that happened, and when.
#[derive(Clone, Copy)]
pub(super) struct Step<'a> {
    pub what: What<'a>,
    pub time: Time,
    pub position: Option<&'a Position>,
    /// Live steps come one by one. The others are from a page.
    pub is_live: bool,
}

#[derive(Clone, Copy)]
pub(super) enum What<'a> {
    Item(ItemStep<'a>),
    TurnCompleted {
        metrics: &'a [AgentMetric],
        turn: Option<&'a str>,
    },
    TurnEnded,
    Permission,
    /// Nothing to show, but a thought ends with it.
    Other,
}

#[derive(Clone, Copy)]
pub(super) struct ItemStep<'a> {
    pub provider: &'a str,
    pub item: &'a Item,
    pub turn: Option<&'a str>,
    pub metrics: &'a [AgentMetric],
}

/// Adds one step to the rows. `taken` has IDs that a new reply may not have.
pub(super) fn reduce(rows: &mut Lane, step: Step<'_>, taken: Option<&HashSet<&str>>) {
    match step.what {
        What::Item(own) => {
            let before = own.turn.map(|_| rows.clone());
            reduce_item(rows, own, step, taken);
            if let (Some(turn), Some(before)) = (own.turn, before) {
                tag(rows, &before, turn);
            }
            metrics::stamp_completed(rows, own.metrics, own.turn);
            if !matches!(own.item, Item::Reasoning(_)) {
                finish_thoughts(rows);
            }
        }
        What::TurnCompleted { metrics, turn } => {
            finish_thoughts(rows);
            metrics::stamp_completed(rows, metrics, turn);
        }
        What::TurnEnded | What::Permission | What::Other => finish_thoughts(rows),
    }
}

/// Makes rows of a whole page.
pub(super) fn reduce_all<'a>(
    steps: impl IntoIterator<Item = Step<'a>>,
    taken: Option<&HashSet<&str>>,
) -> Lane {
    let mut rows = vec![];
    for step in steps {
        reduce(&mut rows, step, taken);
    }
    finish_thoughts(&mut rows);
    rows
}

/// What this step wrote belongs to its turn. The original compares place by place, so rows that
/// only moved are tagged too.
fn tag(rows: &mut Lane, before: &Lane, turn: &str) {
    for (index, row) in rows.iter_mut().enumerate() {
        let is_written = before.get(index).is_none_or(|old| !Arc::ptr_eq(old, row));
        if is_written && row.turn.as_deref() != Some(turn) {
            Arc::make_mut(row).turn = Some(turn.into());
        }
    }
}

fn reduce_item(
    rows: &mut Lane,
    ItemStep {
        provider,
        item,
        turn,
        ..
    }: ItemStep<'_>,
    step: Step<'_>,
    taken: Option<&HashSet<&str>>,
) {
    match item {
        Item::UserMessage(said) => {
            if let Some(row) = prompt::row_of(said, rows.len(), turn, step)
                && prompt::merge(rows, &row).is_none()
            {
                rows.push(Arc::new(row));
            }
        }
        Item::AssistantMessage(said) => {
            append_reply(
                rows,
                &said.text,
                said.message_id.as_deref(),
                turn,
                step,
                taken,
            );
        }
        Item::Reasoning(said) => append_thought(rows, &said.text, turn, step),
        Item::Option(call) => tool_call::append(rows, provider, call, turn, step),
        Item::Todo(list) => {
            let tasks = list.items.iter().map(tasks::task_of).collect();
            tasks::append(rows, provider, tasks, step);
        }
        Item::Error(error) => {
            let notice = Notice {
                level: Level::Error,
                is_error: true,
                message: error.message.clone(),
            };
            append_notice(rows, notice, step);
        }
        Item::Notification(notice) => {
            let level = match notice.level {
                AgentTimelineItemPayloadNotificationLevel::Info => Level::Info,
                AgentTimelineItemPayloadNotificationLevel::Warning => Level::Warning,
                AgentTimelineItemPayloadNotificationLevel::Error => Level::Error,
            };
            let notice = Notice {
                level,
                is_error: false,
                message: notice.message.clone(),
            };
            append_notice(rows, notice, step);
        }
        Item::Compaction(compaction) => append_compaction(rows, compaction, step),
        Item::ProviderSwitch(switch) => append_switch(rows, switch, step),
        Item::Plugin(plugin) => append_plugin(rows, plugin, turn, step),
    }
}

/// An ID that a row of this kind gets in this place.
pub(super) fn new_id(kind: &str, text: &str, time: Time, place: usize) -> String {
    let place = i64::try_from(place).unwrap_or(i64::MAX);
    format!("{kind}_{}_{}_{}", time.0, hash(text), base36(place))
}

/// Where a reply goes on, although a notice or a plugin came in between. If nothing did, it is the
/// [`last_reply`].
pub(super) fn interrupted_reply(
    rows: &Lane,
    message_id: &str,
    turn: Option<&str>,
) -> Option<usize> {
    let is_aside = |row: &Arc<Row>| matches!(row.content, Content::Notice(_) | Content::Plugin(_));
    let index = rows.iter().rposition(|row| !is_aside(row))?;
    let row = &rows[index];
    let goes_on = row.turn.as_deref() == turn
        && row
            .reply()
            .is_some_and(|reply| reply.message_id.as_deref() == Some(message_id));
    goes_on.then_some(index)
}

/// Whether the last row is the reply that a piece with this ID goes on with.
pub(super) fn last_reply(rows: &Lane, message_id: Option<&str>) -> Option<usize> {
    let reply = rows.last()?.reply()?;
    let is_same = message_id.is_none() || reply.message_id.as_deref() == message_id;
    is_same.then(|| rows.len() - 1)
}

fn append_reply(
    rows: &mut Lane,
    text: &str,
    message_id: Option<&str>,
    turn: Option<&str>,
    step: Step<'_>,
    taken: Option<&HashSet<&str>>,
) {
    let text = piece(text);
    if text.is_empty() {
        return;
    }
    let goes_on = last_reply(rows, message_id).or_else(|| {
        let id = message_id.filter(|_| step.is_live)?;
        interrupted_reply(rows, id, turn)
    });
    if let Some(index) = goes_on {
        let row = Arc::make_mut(&mut rows[index]);
        row.time = step.time;
        row.advance(step.position);
        if let Content::Reply(reply) = &mut row.content {
            reply.text.push_str(&text);
        }
        return;
    }
    if !has_content(&text) {
        return;
    }
    let id = reply_id(rows, message_id, &text, step.time, taken);
    let reply = Reply {
        text,
        message_id: message_id.map(Into::into),
    };
    let row = Row::new(id, step.time, step.position, Content::Reply(reply));
    rows.push(Arc::new(row));
}

fn reply_id(
    rows: &Lane,
    message_id: Option<&str>,
    text: &str,
    time: Time,
    taken: Option<&HashSet<&str>>,
) -> String {
    let Some(message_id) = message_id else {
        return new_id("assistant", trim(text), time, rows.len());
    };
    let is_free = |id: &str| {
        !taken.is_some_and(|taken| taken.contains(id)) && !rows.iter().any(|row| row.id == id)
    };
    if is_free(message_id) {
        return message_id.into();
    }
    let part = format!("{message_id}:segment:{}", base36(time.0));
    if is_free(&part) {
        return part;
    }
    let mut ids = (1..).map(|number| format!("{part}:{}", base36(number)));
    ids.find(|id| is_free(id)).unwrap_or(part)
}

/// Whether a piece of a thought goes on with this row. Something that shows no row still splits
/// thoughts, so the numbers have to follow each other.
pub(super) fn goes_on(row: &Row, turn: Option<&str>, position: Option<&Position>) -> bool {
    row.thought().is_some()
        && row.turn.as_deref() == turn
        && match (&row.position, position) {
            (Some(own), Some(next)) => own.epoch == next.epoch && own.seq + 1 == next.start,
            _ => true,
        }
}

fn append_thought(rows: &mut Lane, text: &str, turn: Option<&str>, step: Step<'_>) {
    let text = piece(text);
    if let Some(row) = rows
        .last_mut()
        .filter(|row| goes_on(row, turn, step.position))
    {
        let row = Arc::make_mut(row);
        row.time = step.time;
        row.advance(step.position);
        if let Content::Thought(thought) = &mut row.content {
            thought.text.push_str(&text);
            thought.is_streaming = true;
        }
        return;
    }
    if !has_content(&text) {
        return;
    }
    let id = new_id("thought", trim(&text), step.time, rows.len());
    let thought = Thought {
        text,
        is_streaming: true,
    };
    let row = Row::new(id, step.time, step.position, Content::Thought(thought));
    rows.push(Arc::new(row));
}

fn append_notice(rows: &mut Lane, notice: Notice, step: Step<'_>) {
    let kind = if notice.is_error {
        "error"
    } else {
        "notification"
    };
    let id = new_id(kind, &notice.message, step.time, rows.len());
    let row = Row::new(id, step.time, step.position, Content::Notice(notice));
    match rows.iter_mut().find(|own| own.id == row.id) {
        Some(own) => *own = Arc::new(row),
        None => rows.push(Arc::new(row)),
    }
}

/// Older ones can stay open, after an attempt that was interrupted.
pub(super) fn open_compaction(rows: &Lane) -> Option<usize> {
    rows.iter()
        .rposition(|row| matches!(&row.content, Content::Compaction(own) if !own.is_done))
}

/// The end of a compaction keeps the time of its start.
pub(super) fn finish_compaction(row: &mut Row, done: &Compaction, position: Option<&Position>) {
    row.advance(position);
    if let Content::Compaction(own) = &mut row.content {
        own.is_done = true;
        own.is_automatic = done.is_automatic.or(own.is_automatic);
        if done.tokens_before.is_some() {
            own.tokens_before = done.tokens_before;
        }
    }
}

fn append_compaction(rows: &mut Lane, item: &AgentTimelineItemPayloadCompaction, step: Step<'_>) {
    let is_done = item.status == CompactionStatus::Completed;
    let compaction = Compaction {
        is_done,
        is_automatic: item.trigger.map(|trigger| trigger == Trigger::Auto),
        tokens_before: item.pre_tokens,
    };
    if let Some(index) = open_compaction(rows).filter(|_| is_done) {
        let row = Arc::make_mut(&mut rows[index]);
        return finish_compaction(row, &compaction, step.position);
    }
    let status = if is_done { "completed" } else { "loading" };
    let id = new_id("compaction", status, step.time, rows.len());
    let content = Content::Compaction(compaction);
    rows.push(Arc::new(Row::new(id, step.time, step.position, content)));
}

fn append_switch(rows: &mut Lane, item: &AgentTimelineItemPayloadProviderSwitch, step: Step<'_>) {
    let providers = (&*item.from_provider, &*item.to_provider);
    let id = match step.position {
        Some(at) => format!("provider_switch:{}:{}", at.epoch, at.start),
        None => {
            let text = format!("{}->{}", providers.0, providers.1);
            new_id("provider_switch", &text, step.time, rows.len())
        }
    };
    let content = Content::ProviderSwitch(Box::new(ProviderSwitch {
        pending: None,
        switched: Switched::Done(item.clone()),
    }));
    let new = Row::new(id, step.time, step.position, content);
    let mut waiting = None;
    for (index, row) in rows.iter().enumerate() {
        let Content::ProviderSwitch(own) = &row.content else {
            continue;
        };
        let is_there = match (&row.position, step.position) {
            (Some(own), Some(new)) => own.epoch == new.epoch && own.start == new.start,
            _ => false,
        };
        if is_there || row.id == new.id {
            return;
        }
        if waiting.is_none()
            && own.pending.is_some()
            && row.position.is_none()
            && own.providers() == providers
        {
            waiting = Some(index);
        }
    }
    // The row that was shown before the daemon did it stays where it is.
    if let Some(index) = waiting {
        let id = rows[index].id.clone();
        rows[index] = Arc::new(Row { id, ..new });
        return;
    }
    let is_unconfirmed = |row: &Arc<Row>| row.is_unconfirmed();
    let at = rows.iter().rposition(|row| !is_unconfirmed(row));
    rows.insert(at.map_or(0, |at| at + 1), Arc::new(new));
}

fn append_plugin(
    rows: &mut Lane,
    item: &AgentTimelineItemPayloadPlugin,
    turn: Option<&str>,
    step: Step<'_>,
) {
    let id = format!("{}/{}", item.plugin_id, item.id);
    let content = Content::Plugin(Box::new(Plugin {
        plugin_id: item.plugin_id.clone(),
        item_id: item.id.clone(),
        kind: item.kind.clone(),
        version: item.version,
        data: item.data.clone(),
    }));
    let mut new = Row::new(id, step.time, step.position, content);
    let Some(own) = rows.iter_mut().find(|row| row.is_same_thing(&new)) else {
        rows.push(Arc::new(new));
        return;
    };
    new.id.clone_from(&own.id);
    new.position = super::row::advanced(own.position.as_ref(), step.position);
    if own.turn.as_deref() == turn {
        new.metrics.clone_from(&own.metrics);
    }
    *own = Arc::new(new);
}
