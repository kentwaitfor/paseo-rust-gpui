//! From the rows of a chat to what there is to see.

use std::collections::HashSet;
use std::sync::Arc;

use paseo_client::chat::{Content, Prompt, Row, Rows, Thought, Time, ToolStatus};
use paseo_client::directory::OpenTurn;
use paseo_protocol::{
    AgentMessage, AgentMessageEvent as Event, AgentPermissionRequestPayloadDetail as Detail,
    AgentPermissionRequestPayloadDetailPlainText as PlainText,
    AgentPermissionRequestPayloadDetailPlainTextIcon as PlainTextIcon,
};

use crate::folding::{Folding, LiveTurn, Turns, fold};
use crate::grouping::{Grouped, group};
use crate::item::{Item, Message};
use crate::layout::{Footer, Lanes, Placed, lay_out};
use crate::timing;

/// How much of the agent's work the user wants to see.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Display {
    /// Every tool call.
    Full,
    /// Tool calls that follow each other are one line.
    Grouped,
    /// And finished turns show only their last reply.
    #[default]
    Folded,
}

/// What a chat looks like depends on this besides its rows.
#[derive(Debug, Clone, Copy)]
pub struct Around<'a> {
    pub display: Display,
    /// The user wants to see all thoughts. Then they are not in groups.
    pub shows_thoughts: bool,
    /// The turn that runs.
    pub turn: Option<&'a OpenTurn>,
    pub waits_for_permission: bool,
    /// By the prompt above them, the turns that the user unfolded.
    pub opened: &'a HashSet<String>,
    /// And those that ended while the user looked into one of their calls. They don't fold.
    pub kept: &'a HashSet<String>,
}

/// What there is to see of a chat.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub placed: Vec<Placed>,
    /// How many of them have settled. The others change all the time.
    pub settled: usize,
    /// Of the last turn, if none runs.
    pub footer: Option<Footer>,
    /// When the turn that runs started.
    pub running_since: Option<Time>,
    pub live_turn: Option<LiveTurn>,
}

pub fn show(rows: &Rows, around: &Around<'_>) -> Shown {
    let is_active = around.turn.is_some();
    let active_turn = around.turn.and_then(|turn| turn.id.as_deref());
    let latest = rows.live.last().or(rows.settled.last());
    // The turn that runs is not the one of the last thought, so that one is done.
    let is_replaced = latest.is_some_and(|row| {
        is_thought(row) && row.turn.is_some() && row.turn.as_deref() != active_turn
    });
    let is_working = is_active && !is_replaced;
    let is_thinking = is_working && !around.waits_for_permission;
    let still_thinks = rows.live.is_empty() && is_thinking;
    let count = rows.settled.len();
    let settled = rows
        .settled
        .iter()
        .enumerate()
        .filter_map(|(index, row)| item_of(row, still_thinks && index + 1 == count))
        .collect();
    let live = rows.live.iter();
    let live = live.filter_map(|row| item_of(row, is_thinking)).collect();

    let grouped = match around.display {
        Display::Full => Grouped { settled, live },
        Display::Grouped | Display::Folded => {
            group(settled, live, !around.shows_thoughts, is_working)
        }
    };
    let turns = Turns {
        is_last_open: is_last_turn_open(&grouped, is_active, active_turn),
        opened: around.opened,
        kept: around.kept,
    };
    let folding = match around.display {
        Display::Folded => fold(&grouped.settled, &turns),
        Display::Full | Display::Grouped => Folding {
            items: grouped.settled,
            ..Folding::default()
        },
    };
    let settled = folding.items.len();
    let mut items = folding.items;
    items.extend(grouped.live);
    let lanes = Lanes {
        timings: timing::time(&items, is_active),
        items,
        settled,
        nested: folding.nested,
    };
    let (placed, footer) = lay_out(lanes, is_active);
    Shown {
        placed,
        settled,
        footer,
        running_since: around.turn.and_then(|turn| turn.started),
        live_turn: folding.live,
    }
}

impl Shown {
    /// The item that took the place of another one: its group, or the prompt of its folded turn.
    pub fn stand_in(&self, id: &str) -> Option<&str> {
        let has = |item: &Item| item.id() == id || item.calls().iter().any(|call| call.id == id);
        for placed in &self.placed {
            match &placed.item {
                Item::Folded(folded) if folded.items.iter().any(has) => {
                    return (!folded.is_open).then_some(&*folded.host);
                }
                Item::Group(group) if group.id != id && has(&placed.item) => {
                    return Some(&group.id);
                }
                _ => {}
            }
        }
        None
    }
}

fn is_last_turn_open(grouped: &Grouped, is_active: bool, active_turn: Option<&str>) -> bool {
    let last = grouped.settled.last();
    let turn = last.and_then(Item::turn);
    match grouped.live.first() {
        Some(first) => {
            let is_another = active_turn.is_some() && turn.is_some() && active_turn != turn;
            !is_another && last.is_none_or(|last| last.goes_on_with(first))
        }
        None => is_active && (turn.is_none() || turn == active_turn),
    }
}

fn is_thought(row: &Row) -> bool {
    matches!(row.content, Content::Thought(_))
}

/// `None` for what does not show. A thought only shows as unfinished with `is_thinking`.
fn item_of(row: &Arc<Row>, is_thinking: bool) -> Option<Item> {
    let with = |content| {
        Item::Row(Arc::new(Row {
            id: row.id.clone(),
            position: row.position.clone(),
            turn: row.turn.clone(),
            time: row.time,
            metrics: row.metrics.clone(),
            content,
        }))
    };
    let item = match &row.content {
        Content::Thought(thought) if thought.is_streaming && !is_thinking => {
            with(Content::Thought(Thought {
                is_streaming: false,
                ..thought.clone()
            }))
        }
        Content::Prompt(prompt) => match spoken(&prompt.text) {
            Some(text) => with(Content::Prompt(Prompt {
                text: text.into(),
                ..prompt.clone()
            })),
            None => Item::Row(row.clone()),
        },
        Content::ToolCall(call) => {
            if let Some(message) = &call.agent_message {
                let Some(name) = notice_name(message) else {
                    return Some(Item::Message(Arc::new(Message {
                        id: row.id.clone(),
                        position: row.position.clone(),
                        turn: row.turn.clone(),
                        time: row.time,
                        text: message.text.clone(),
                        sender: message.sender.clone(),
                    })));
                };
                let mut call = call.clone();
                call.name = name.into();
                call.detail = notice(message);
                call.agent_message = None;
                return Some(with(Content::ToolCall(call)));
            }
            // A plan that waits for an answer shows with the permissions.
            let waits = call.name == "ExitPlanMode"
                || call.name == "plan_approval" && call.status == ToolStatus::Running;
            if waits {
                return None;
            }
            Item::Row(row.clone())
        }
        _ => Item::Row(row.clone()),
    };
    Some(item)
}

/// Daemons before 0.18.1 also send news about another agent as a message from it. This is how newer
/// ones call the news. `None` for a message that the other agent wrote.
fn notice_name(message: &AgentMessage) -> Option<&'static str> {
    match message.event {
        Event::Message => None,
        Event::Finished => Some("agent_finished"),
        Event::Errored => Some("agent_errored"),
        Event::PermissionRequired => Some("agent_needs_permission"),
        Event::Closed => Some("agent_closed"),
    }
}

fn notice(message: &AgentMessage) -> Detail {
    let sender = &message.sender;
    Detail::PlainText(Box::new(PlainText {
        r#type: Default::default(),
        label: Some(sender.title.as_ref().unwrap_or(&sender.id).clone()),
        text: Some(message.text.clone()),
        icon: Some(PlainTextIcon::Bot),
    }))
}

/// What the user said, if the prompt was spoken. The daemon wraps it for the agent.
fn spoken(text: &str) -> Option<&str> {
    const END: &str = "</spoken-input>";
    let inside = trim(text).strip_prefix("<spoken-input>")?;
    let mut ends = inside.match_indices(END);
    ends.find_map(|(end, _)| {
        let rest = trim(&inside[end + END.len()..]);
        let explains = rest
            .strip_prefix("<instruction>This message was spoken by the user.")
            .is_some_and(|rest| rest.ends_with("</instruction>"));
        (rest.is_empty() || explains).then(|| trim(&inside[..end]))
    })
}

/// As JavaScript does it.
fn trim(text: &str) -> &str {
    text.trim_matches(|char: char| char == '\u{feff}' || (char.is_whitespace() && char != '\u{85}'))
}
