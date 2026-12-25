//! Prompts, which a client shows before the daemon tells of them.

use std::sync::Arc;

use paseo_protocol::AgentTimelineItemPayloadUserMessage;

use super::Rows;
use super::reduce::{Lane, Step, new_id};
use super::row::{Content, Image, Prompt, Row};
use super::text::{has_content, piece, trim};

/// `None` if there is nothing in it.
pub(super) fn row_of(
    said: &AgentTimelineItemPayloadUserMessage,
    place: usize,
    turn: Option<&str>,
    step: Step<'_>,
) -> Option<Row> {
    let text = piece(&said.text);
    let (row, has_content) = row_and_content(said, &text, place, turn, step);
    has_content.then_some(row)
}

/// Also says whether there is anything in it. `spaces` make the ID if there is nothing else.
fn row_and_content(
    said: &AgentTimelineItemPayloadUserMessage,
    spaces: &str,
    place: usize,
    turn: Option<&str>,
    step: Step<'_>,
) -> (Row, bool) {
    let text = piece(&said.text);
    let images = said.images.clone().unwrap_or_default();
    let filled = |id: &Option<String>| id.clone().filter(|id| !id.is_empty());
    let (client_id, message_id) = (filled(&said.client_message_id), filled(&said.message_id));
    let id = client_id.clone().or(message_id.clone()).unwrap_or_else(|| {
        let image = images.first().map_or("image", |image| &image.id);
        let seed = [trim(&text), spaces, image];
        let seed = seed.into_iter().find(|seed| !seed.is_empty());
        new_id("user", seed.unwrap_or("image"), step.time, place)
    });
    let has_content = has_content(&text) || !images.is_empty();
    let content = Content::Prompt(Prompt {
        text,
        client_id,
        message_id,
        images: images.into_iter().map(Image::Uploaded).collect(),
        attachments: vec![],
    });
    let mut row = Row::new(id, step.time, step.position, content);
    row.turn = turn.map(Into::into);
    (row, has_content)
}

/// Whether what the daemon tells is this prompt. Daemons before 0.2 did not repeat the client's ID,
/// so there the text has to do.
fn matches(own: &Prompt, told: &Prompt) -> bool {
    if let (Some(own), Some(told)) = (&own.client_id, &told.client_id) {
        return own == told;
    }
    match (&own.message_id, &told.message_id) {
        (Some(own), Some(told)) => own == told,
        (None, Some(told_id)) if own.client_id.is_some() => {
            own.client_id.as_ref() == Some(told_id) || own.text == told.text
        }
        _ => false,
    }
}

/// Finds the prompt that the daemon tells of, adds what is new about it, and says where it is.
pub(super) fn merge(rows: &mut Lane, told: &Row) -> Option<usize> {
    let new = told.prompt()?;
    let is_it = |row: &Arc<Row>| row.prompt().is_some_and(|own| matches(own, new));
    let index = rows.iter().position(is_it)?;
    let own = &rows[index];
    let mut merged = Row::clone(own);
    merged.advance(told.position.as_ref());
    if told.turn.is_some() {
        merged.turn.clone_from(&told.turn);
    }
    if let Content::Prompt(prompt) = &mut merged.content {
        if prompt.images.is_empty() {
            prompt.images.clone_from(&new.images);
        }
        if new.client_id.is_some() {
            prompt.client_id.clone_from(&new.client_id);
        }
        if new.message_id.is_some() {
            prompt.message_id.clone_from(&new.message_id);
        }
    }
    if merged != **own {
        rows[index] = Arc::new(merged);
    }
    Some(index)
}

/// Like [`merge`], and takes the prompt out.
pub(super) fn take(rows: &mut Lane, told: &Row) -> Option<Arc<Row>> {
    merge(rows, told).map(|index| rows.remove(index))
}

pub(super) fn client_id(row: &Row) -> Option<String> {
    row.prompt()?.client_id.clone()
}

/// What to do with a prompt that the client did not have.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Unknown {
    Settled,
    /// Before the first page, everything new waits in the live part.
    Live,
}

/// Adds a prompt that the daemon tells of. Gives the client's ID if it was one of its own.
pub(super) fn hear(
    rows: &mut Rows,
    said: &AgentTimelineItemPayloadUserMessage,
    turn: Option<&str>,
    step: Step<'_>,
    unknown: Unknown,
) -> Option<String> {
    let place = rows.settled.len() + rows.live.len();
    let (told, has_content) = row_and_content(said, "", place, turn, step);
    if unknown == Unknown::Live {
        for lane in [&mut rows.settled, &mut rows.live] {
            if let Some(index) = merge(lane, &told) {
                return client_id(&lane[index]);
            }
        }
        if has_content {
            rows.live.push(Arc::new(told));
        }
        return None;
    }
    rows.settle();
    let settled = &mut rows.settled;
    let Some(index) = merge(settled, &told) else {
        if has_content {
            settled.push(Arc::new(told));
        }
        return None;
    };
    // A page has it in its true place. A live one stays, unless another turn went past it.
    if !step.is_live || is_overtaken(settled, index) {
        let row = settled.remove(index);
        settled.push(row);
        return client_id(settled.last()?);
    }
    client_id(&settled[index])
}

fn is_overtaken(rows: &Lane, index: usize) -> bool {
    let previous = index.checked_sub(1).map(|index| &rows[index]);
    let mut later = rows[index + 1..].iter().filter(|row| !row.is_unconfirmed());
    later.any(|row| {
        let Some(previous) = previous else {
            return true;
        };
        let is_other_turn =
            previous.turn.is_some() && row.turn.is_some() && previous.turn != row.turn;
        row.prompt().is_some() || is_other_turn
    })
}
