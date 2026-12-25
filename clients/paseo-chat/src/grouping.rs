//! Puts tool calls and thoughts that follow each other into groups.

use std::sync::Arc;

use paseo_client::chat::{Content, Row, starts_turn};
use paseo_protocol::AgentPermissionRequestPayloadDetail as Detail;

use crate::item::{Group, Item, is_running};

/// The settled part of a chat and the live one, with their groups.
pub(crate) struct Grouped {
    pub(crate) settled: Vec<Item>,
    pub(crate) live: Vec<Item>,
}

/// Where the group will be that takes in calls right now.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// At the end of the settled part, which has this many of the calls.
    Settled(usize),
    Live,
}

/// `groups_thoughts` is off if the user wants to see all thoughts. With `is_active`, the agent may
/// go on with the last group.
pub(crate) fn group(
    settled: Vec<Item>,
    live: Vec<Item>,
    groups_thoughts: bool,
    is_active: bool,
) -> Grouped {
    let (mut settled, open) = group_settled(settled, groups_thoughts);
    let mut place = match open.len() {
        0 => Place::Live,
        count => Place::Settled(count),
    };
    let mut calls = open;
    let mut grouped = vec![];

    let mut flush = |calls: Vec<Arc<Row>>, place, is_done, grouped: &mut Vec<Item>| match place {
        Place::Live => grouped.extend(item_of(calls)),
        Place::Settled(count) if calls.len() > count => {
            // While it goes on, the row above does not move on with it.
            let host = if is_done { calls.len() } else { count } - 1;
            if let Some(last) = settled.last_mut() {
                *last = Item::Group(Arc::new(Group::new(calls, host)));
            }
        }
        Place::Settled(_) => {}
    };
    for item in live {
        let call = groupable(&item, groups_thoughts).cloned();
        if call.is_none() || !goes_on(&calls, &item) {
            flush(std::mem::take(&mut calls), place, true, &mut grouped);
            place = Place::Live;
        }
        match call {
            Some(call) => calls.push(call),
            None => grouped.push(item),
        }
    }
    // The agent can be idle for the client while its call runs already.
    let is_done = !is_active && !calls.iter().any(|call| is_running(call));
    flush(calls, place, is_done, &mut grouped);
    Grouped {
        settled,
        live: grouped,
    }
}

/// Also gives the calls at the end, which can get company.
fn group_settled(items: Vec<Item>, groups_thoughts: bool) -> (Vec<Item>, Vec<Arc<Row>>) {
    let mut grouped = vec![];
    let mut calls: Vec<Arc<Row>> = vec![];
    for item in items {
        let call = groupable(&item, groups_thoughts).cloned();
        if call.is_none() || !goes_on(&calls, &item) {
            grouped.extend(item_of(std::mem::take(&mut calls)));
        }
        match call {
            Some(call) => calls.push(call),
            None => grouped.push(item),
        }
    }
    grouped.extend(item_of(calls.clone()));
    (grouped, calls)
}

fn goes_on(calls: &[Arc<Row>], item: &Item) -> bool {
    calls
        .last()
        .is_none_or(|last| Item::Row(last.clone()).goes_on_with(item))
}

fn item_of(mut calls: Vec<Arc<Row>>) -> Option<Item> {
    if calls.len() < 2 {
        return calls.pop().map(Item::Row);
    }
    let last = calls.len() - 1;
    Some(Item::Group(Arc::new(Group::new(calls, last))))
}

fn groupable(item: &Item, groups_thoughts: bool) -> Option<&Arc<Row>> {
    let Item::Row(row) = item else {
        return None;
    };
    let is_groupable = match &row.content {
        Content::Thought(_) => groups_thoughts,
        Content::ToolCall(call) => {
            !starts_turn(row)
                && !matches!(call.detail, Detail::Plan(_))
                && call.name.trim().to_lowercase() != "speak"
        }
        _ => false,
    };
    is_groupable.then_some(row)
}
