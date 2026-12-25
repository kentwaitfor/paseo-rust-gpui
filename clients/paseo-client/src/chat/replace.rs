//! Takes over a page as the whole chat, and keeps what the page cannot know yet.

use std::collections::HashSet;
use std::sync::Arc;

use super::reduce::{Lane, finish_compaction, open_compaction};
use super::row::{Content, Position, ProviderSwitch, Row, advanced};
use super::{Rows, prompt, tool_call};

/// How far a page speaks for the chat.
#[derive(Clone, Copy)]
pub(super) struct Reach<'a> {
    pub epoch: &'a str,
    /// `None` for a page without rows.
    pub end: Option<i64>,
}

impl Reach<'_> {
    fn is_before(self, at: &Position) -> bool {
        *at.epoch == *self.epoch && self.end.is_none_or(|end| at.seq > end)
    }
}

/// `sending` has the prompts that are on their way to the daemon. `goes_on` says that the page is
/// from the same history as the rows. Gives the prompts of this client that the page confirms.
pub(super) fn replace(
    rows: &mut Rows,
    page: Lane,
    sending: &[String],
    goes_on: bool,
    reach: Reach<'_>,
) -> Vec<String> {
    let is_sending = |row: &Row| {
        let id = prompt::client_id(row);
        id.is_some_and(|id| sending.contains(&id))
    };
    let asked_switches: Vec<_> = rows.settled.iter().chain(&rows.live).cloned().collect();
    let is_own = |row: &Arc<Row>| prompt::client_id(row).is_some();
    let mut own: Lane = std::mem::take(&mut rows.settled);
    own.retain(is_own);
    let mut confirmed = vec![];
    for row in page {
        let known = match &row.content {
            Content::Prompt(_) => {
                prompt::take(&mut own, &row).or_else(|| prompt::take(&mut rows.live, &row))
            }
            _ => None,
        };
        if let Some(id) = known.as_deref().and_then(prompt::client_id)
            && !confirmed.contains(&id)
        {
            confirmed.push(id);
        }
        rows.settled.push(known.unwrap_or(row));
    }

    let mut later = vec![];
    for row in own {
        let stays = if goes_on {
            row.is_unconfirmed()
        } else {
            is_sending(&row)
        };
        if stays {
            if let Some(switch) = asked_switch(&asked_switches, &row, rows.settled.last()) {
                rows.settled.push(switch);
            }
            rows.settled.push(row);
        } else if goes_on && row.position.as_ref().is_some_and(|at| reach.is_before(at)) {
            later.push(row);
        }
    }
    later.append(&mut rows.live);
    let last_reply = rows.settled.last().and_then(|row| row.reply());
    later.retain(|row| {
        if !goes_on {
            return is_sending(row);
        }
        let continues = |own: &str| last_reply.is_some_and(|last| own.starts_with(&last.text));
        row.position.as_ref().is_none_or(|at| reach.is_before(at))
            || row.reply().is_some_and(|reply| continues(&reply.text))
    });
    rows.live = later;
    fold_in(rows);
    continue_reply(rows);
    confirmed
}

/// The switch of the provider that was asked together with this prompt, unless it is done.
fn asked_switch(all: &[Arc<Row>], prompt: &Row, last: Option<&Arc<Row>>) -> Option<Arc<Row>> {
    let id = prompt::client_id(prompt)?;
    let switch_of = |row: &Row| match &row.content {
        Content::ProviderSwitch(switch) => Some(ProviderSwitch::clone(switch)),
        _ => None,
    };
    let is_it = |row: &&Arc<Row>| {
        let switch = switch_of(row).filter(|_| row.position.is_none());
        switch.is_some_and(|switch| switch.pending.as_ref() == Some(&id))
    };
    let row = all.iter().rfind(is_it)?;
    let done = last.and_then(|last| switch_of(last));
    let is_done = done.is_some_and(|done| {
        switch_of(row).is_some_and(|asked| asked.providers() == done.providers())
    });
    (!is_done).then(|| row.clone())
}

/// Live rows can be updates of rows that are on the page. They go into those.
fn fold_in(rows: &mut Rows) {
    let settled = &mut rows.settled;
    rows.live.retain(|row| !fold_row_in(settled, row));
    let known: HashSet<&str> = settled.iter().map(|row| &*row.id).collect();
    rows.live
        .retain(|row| row.reply().is_some() || !known.contains(&*row.id));
}

fn fold_row_in(settled: &mut Lane, row: &Arc<Row>) -> bool {
    if let Content::Plugin(_) = row.content {
        let Some(own) = settled.iter_mut().find(|own| own.is_same_thing(row)) else {
            return false;
        };
        *own = Arc::new(Row {
            position: advanced(own.position.as_ref(), row.position.as_ref()),
            ..Row::clone(row)
        });
        return true;
    }
    if row.position.is_none() {
        return false;
    }
    match &row.content {
        Content::ToolCall(call) => {
            let Some(own) = settled.iter_mut().find(|own| own.is_same_thing(row)) else {
                return false;
            };
            *own = Arc::new(tool_call::merge(own, call, row.time, row.position.as_ref()));
            true
        }
        Content::Tasks(new) => {
            let Some(last) = settled.last_mut() else {
                return false;
            };
            if !matches!(&last.content, Content::Tasks(own) if own.provider == new.provider) {
                return false;
            }
            let last = Arc::make_mut(last);
            last.advance(row.position.as_ref());
            last.time = row.time;
            if let Content::Tasks(own) = &mut last.content {
                own.tasks.clone_from(&new.tasks);
            }
            true
        }
        Content::Compaction(done) if done.is_done => {
            let Some(index) = open_compaction(settled) else {
                return false;
            };
            let own = Arc::make_mut(&mut settled[index]);
            finish_compaction(own, done, row.position.as_ref());
            true
        }
        _ => false,
    }
}

/// If the page ends with the start of the live reply, both become one live reply again.
fn continue_reply(rows: &mut Rows) {
    let (Some(live), Some(last)) = (rows.live.first(), rows.settled.last()) else {
        return;
    };
    let (Some(live_reply), Some(last_reply)) = (live.reply(), last.reply()) else {
        return;
    };
    let is_newer = match (&live.position, &last.position) {
        (Some(live), Some(last)) => live.epoch == last.epoch && live.seq > last.seq,
        _ => false,
    };
    let continues = live_reply.text.starts_with(&last_reply.text);
    let has_same_id = live_reply.message_id == last_reply.message_id;
    let goes_on = is_newer && has_same_id && (live_reply.message_id.is_some() || continues);
    let text = match (goes_on, continues) {
        (true, true) => live_reply.text.clone(),
        (true, false) => format!("{}{}", last_reply.text, live_reply.text),
        (false, true) => last_reply.text.clone(),
        (false, false) => return,
    };
    let position = match (&live.position, &last.position) {
        (None, _) => None,
        (live, last) => advanced(last.as_ref(), live.as_ref()),
    };
    let mut joined = Row::clone(live);
    joined.position = position;
    if let Content::Reply(reply) = &mut joined.content {
        reply.text = text;
    }
    rows.live[0] = Arc::new(joined);
    rows.settled.pop();
}
