//! Figures of a turn, such as its cost. They go on its last reply, or else on its last row.

use std::sync::Arc;

use paseo_protocol::{AgentMetric, AgentTimelineEntryPayload};

use super::reduce::Lane;
use super::row::{Content, Row};

/// Tool calls that stand for a prompt which the daemon delivered.
const DELIVERED_PROMPTS: [&str; 6] = [
    "heartbeat",
    "agent_message",
    "agent_finished",
    "agent_errored",
    "agent_needs_permission",
    "agent_closed",
];

/// Whether a row starts a turn, if the daemon does not say which turn it belongs to.
<<<<<<< HEAD
pub(super) fn starts_turn(row: &Row) -> bool {
=======
pub fn starts_turn(row: &Row) -> bool {
>>>>>>> origin/main
    match &row.content {
        Content::Prompt(_) | Content::ProviderSwitch(_) => true,
        Content::ToolCall(call) => DELIVERED_PROMPTS.contains(&&*call.name),
        _ => false,
    }
}

/// Stamps the turn that just ended.
pub(super) fn stamp_completed(rows: &mut Lane, metrics: &[AgentMetric], turn: Option<&str>) {
    if metrics.is_empty() {
        return;
    }
    let Some(last) = rows.last() else {
        return;
    };
    let is_of_turn = |row: &Arc<Row>| row.turn.as_deref() == turn;
    let index = match turn {
        None => rows.len() - 1,
        Some(_) => match rows.iter().rposition(is_of_turn) {
            Some(index) => index,
            None if last.turn.is_none() => rows.len() - 1,
            None => return,
        },
    };
    stamp(rows, index, metrics);
}

/// Stamps the turns that end in this page.
pub(super) fn stamp_page(rows: &mut Lane, epoch: &str, entries: &[&AgentTimelineEntryPayload]) {
    let stamps: Vec<_> = entries
        .iter()
        .filter_map(|entry| Some((entry, entry.turn_metrics.as_deref()?)))
        .filter(|(_, metrics)| !metrics.is_empty())
        .collect();
    if stamps.is_empty() {
        return;
    }
    for index in 0..rows.len() {
        let Some(seq) = rows[index].position_in(epoch).map(|at| at.seq) else {
            continue;
        };
        let Some((entry, metrics)) = stamps.iter().rfind(|(entry, _)| entry.seq_end == seq) else {
            continue;
        };
        // The entry can have changed a row above its own prompt.
        let mut end = index;
        for (later, row) in rows.iter().enumerate().skip(index + 1) {
            if !row
                .position_in(epoch)
                .is_some_and(|at| at.start <= entry.seq_start)
            {
                break;
            }
            if entry.turn_id.is_none() || row.turn == entry.turn_id {
                end = later;
            }
        }
        stamp(rows, end, metrics);
    }
}

fn stamp(rows: &mut Lane, index: usize, metrics: &[AgentMetric]) {
    let turn = &rows[index].turn;
    let goes_on = |row: &Arc<Row>| match &row.turn {
        Some(own) => turn.as_ref() == Some(own),
        None => !starts_turn(row),
    };
    let last = index
        + rows[index + 1..]
            .iter()
            .take_while(|row| goes_on(row))
            .count();
    if let Some(index) = footer(&rows[..=last])
        && rows[index].metrics != metrics
    {
        Arc::make_mut(&mut rows[index]).metrics = metrics.to_vec();
    }
}

/// Looks for the last row of the turn that these rows end with.
fn footer(rows: &[Arc<Row>]) -> Option<usize> {
    let mut next: Option<&Row> = None;
    let mut turn: Option<&str> = None;
    let mut fallback = None;
    for (index, row) in rows.iter().enumerate().rev() {
        let is_other = next.is_some_and(|next| match (&row.turn, &next.turn) {
            (Some(own), Some(next)) => own != next,
            _ => starts_turn(next),
        });
        let own = row.turn.as_deref();
        if is_other || own.is_some() && turn.is_some() && own != turn {
            break;
        }
        turn = turn.or(own);
        if row.reply().is_some() {
            return Some(index);
        }
        if fallback.is_none() && !starts_turn(row) {
            fallback = Some(index);
        }
        next = Some(row);
    }
    fallback
}
