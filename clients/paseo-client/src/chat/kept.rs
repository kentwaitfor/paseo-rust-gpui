//! A chat as it is kept on the disk, to show at once the next time.
//!
//! Only its newest rows are kept. If they are all there is, and nothing of them gets lost, the chat
//! can also go on from there. Otherwise it only shows them until its first page comes.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::metrics::starts_turn;
use super::replace::{Reach, replace};
use super::row::{Content, Position, Row, Switched, shared_text};
use super::{Chat, Coverage};
use crate::directory::OpenTurn;

const ENOUGH_ROWS: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptChat {
    pub agent: String,
    pub rows: Vec<Row>,
    /// Which part of the chat the rows are, if they are all of it.
    pub stretch: Option<KeptStretch>,
    pub has_older: bool,
    /// The turn that ran, if the rows can miss its end.
    pub unsettled: Option<OpenTurn>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptStretch {
    #[serde(with = "shared_text")]
    pub epoch: Arc<str>,
    pub start: i64,
    pub end: i64,
    pub segment: Option<i64>,
}

impl KeptChat {
    /// `None` if it does not read any more.
    #[must_use]
    pub fn read(agent: &str, text: &str) -> Option<Self> {
        let kept: Self = serde_json::from_str(text).ok()?;
        // The daemon takes rows back by their place, so one without a place would stay forever.
        let is_right = kept.agent == agent && kept.rows.iter().all(|row| row.position.is_some());
        is_right.then_some(kept)
    }

    /// `is_synced` is whether the chat had its first page. Without it, there may be a gap.
    #[must_use]
    pub fn of(
        agent: &str,
        chat: &Chat,
        is_synced: bool,
        has_older: bool,
        unsettled: Option<OpenTurn>,
    ) -> Self {
        let rows = chat.rows.settled.iter().chain(&chat.rows.live);
        let rows: Vec<&Row> = rows
            .map(AsRef::as_ref)
            .filter(|row| !row.is_unconfirmed())
            .collect();
        let coverage = chat.coverage.as_ref().filter(|_| is_synced);
        let stretch = coverage.filter(|coverage| goes_on(&rows, coverage));
        let stretch = stretch.map(|coverage| KeptStretch {
            epoch: coverage.epoch.clone(),
            start: coverage.start,
            end: coverage.end,
            segment: coverage.segment,
        });
        let newest = rows[first_kept(&rows)..].iter().copied();
        Self {
            agent: agent.into(),
            rows: newest
                .filter(|row| !is_asked_switch(row))
                .cloned()
                .collect(),
            has_older: has_older && stretch.is_some(),
            stretch,
            unsettled,
        }
    }
}

impl KeptStretch {
    pub(crate) fn coverage(&self) -> Coverage {
        Coverage {
            segment: self.segment,
            ..Coverage::new(&self.epoch, self.start, self.end)
        }
    }
}

impl Chat {
    /// Puts kept rows before what happened since the chat opened. Gives the prompts of this client
    /// that they confirm.
    pub(crate) fn put_before(&mut self, kept: &KeptChat, sending: &[String]) -> Vec<String> {
        let rows = &mut self.rows;
        let mut live = std::mem::take(&mut rows.settled);
        live.append(&mut rows.live);
        rows.live = live;
        let first = rows.live.iter().find_map(|row| row.position.as_ref());
        // Rows that are only there to show say nothing about what came after them.
        let (epoch, end) = match &kept.stretch {
            Some(stretch) => (stretch.epoch.clone(), Some(stretch.end)),
            None => (first.map_or("".into(), |at| at.epoch.clone()), None),
        };
        let reach = Reach { epoch: &epoch, end };
        let kept_rows = kept.rows.iter().cloned().map(Arc::new).collect();
        self.coverage = kept.stretch.as_ref().map(KeptStretch::coverage);
        replace(&mut self.rows, kept_rows, sending, true, reach)
    }
}

/// Whether a chat with these rows can go on from its end, once they were kept.
fn goes_on(rows: &[&Row], coverage: &Coverage) -> bool {
    let is_within = |at: &Position| {
        at.epoch == coverage.epoch && (coverage.start..=coverage.end).contains(&at.seq)
    };
    coverage.islands.is_empty()
        && rows.len() <= ENOUGH_ROWS
        && rows
            .iter()
            .all(|row| is_kept_whole(row) && row.position.as_ref().is_some_and(is_within))
        && (rows.iter().filter_map(|row| row.position.as_ref())).any(|at| at.seq == coverage.end)
}

fn is_kept_whole(row: &Row) -> bool {
    match &row.content {
        Content::Prompt(prompt) => prompt.images.is_empty() && prompt.attachments.is_empty(),
        _ => !is_asked_switch(row),
    }
}

/// A switch that the daemon has not confirmed is not kept.
fn is_asked_switch(row: &Row) -> bool {
    match &row.content {
        Content::ProviderSwitch(switch) => {
            switch.pending.is_some() || matches!(switch.switched, Switched::Asked { .. })
        }
        _ => false,
    }
}

/// The first of the newest rows. A turn is not cut, so there can be more than enough.
fn first_kept(rows: &[&Row]) -> usize {
    let mut first = rows.len().saturating_sub(ENOUGH_ROWS);
    while first > 0 && continues_turn(rows[first - 1], rows[first]) {
        first -= 1;
    }
    first
}

/// Whether two rows look like one turn. Each prompt of the user starts another one.
fn continues_turn(previous: &Row, next: &Row) -> bool {
    match (&previous.turn, &next.turn) {
        _ if next.prompt().is_some() => false,
        (Some(previous), Some(next)) => previous == next,
        _ => !starts_turn(next),
    }
}

#[cfg(test)]
mod tests {
    use super::super::Rows;
    use super::super::row::{Image, Picture, Prompt, Reply, Time};
    use super::*;

    fn row(seq: i64, turn: &str, content: Content) -> Row {
        let position = Position {
            epoch: "e".into(),
            start: seq,
            seq,
        };
        let mut row = Row::new(format!("r{seq}"), Time(seq), Some(&position), content);
        row.turn = Some(turn.into());
        row
    }

    fn prompt(seq: i64, turn: &str) -> Row {
        let prompt = Prompt {
            text: "hi".into(),
            client_id: Some(format!("c{seq}")),
            message_id: Some(format!("m{seq}")),
            ..Prompt::default()
        };
        row(seq, turn, Content::Prompt(prompt))
    }

    fn reply(seq: i64, turn: &str) -> Row {
        let reply = Reply {
            text: "héllo".into(),
            message_id: None,
        };
        row(seq, turn, Content::Reply(reply))
    }

    fn chat(rows: Vec<Row>) -> Chat {
        let end = i64::try_from(rows.len()).unwrap();
        Chat {
            rows: Rows {
                settled: rows.into_iter().map(Arc::new).collect(),
                live: vec![],
            },
            coverage: Some(Coverage::new(&"e".into(), 1, end)),
        }
    }

    fn keep(chat: &Chat) -> KeptChat {
        let kept = KeptChat::of("a", chat, true, true, None);
        let text = serde_json::to_string(&kept).unwrap();
        assert_eq!(serde_json::from_str::<KeptChat>(&text).unwrap(), kept);
        kept
    }

    #[test]
    fn a_short_chat_can_go_on() {
        let kept = keep(&chat(vec![prompt(1, "t"), reply(2, "t")]));
        assert_eq!(kept.rows.len(), 2);
        assert_eq!(kept.stretch.map(|one| (one.start, one.end)), Some((1, 2)));
        assert!(kept.has_older);
    }

    #[test]
    fn a_long_chat_only_shows_its_newest_turns() {
        // The turn that begins at 40 is longer than what is enough.
        let mut rows: Vec<_> = (1..40).map(|seq| reply(seq, "old")).collect();
        rows.push(prompt(40, "new"));
        rows.extend((41..=120).map(|seq| reply(seq, "new")));
        let kept = keep(&chat(rows));
        assert_eq!(kept.rows[0].id, "r40");
        assert_eq!(
            (kept.rows.len(), kept.stretch, kept.has_older),
            (81, None, false)
        );
    }

    #[test]
    fn a_chat_that_loses_something_cannot_go_on() {
        let with = |change: fn(&mut Chat)| {
            let mut chat = chat(vec![prompt(1, "t"), reply(2, "t")]);
            change(&mut chat);
            keep(&chat)
        };
        let mut pictured = chat(vec![prompt(1, "t"), reply(2, "t")]);
        if let Content::Prompt(prompt) = &mut Arc::make_mut(&mut pictured.rows.settled[0]).content {
            prompt.images.push(Image::Own(Picture {
                id: "p".into(),
                name: None,
                mime: "image/png".into(),
                bytes: [1].into(),
            }));
        }
        let pictured = KeptChat::of("a", &pictured, true, true, None);
        assert_eq!((pictured.rows.len(), pictured.stretch), (2, None));
        let missing_end = with(|chat| chat.coverage.as_mut().unwrap().end = 3);
        assert_eq!((missing_end.rows.len(), missing_end.stretch), (2, None));
        let unnumbered = with(|chat| {
            Arc::make_mut(&mut chat.rows.settled[1]).position = None;
        });
        assert_eq!(unnumbered.stretch, None);
    }

    #[test]
    fn a_prompt_on_its_way_is_not_kept() {
        let mut chat = chat(vec![prompt(1, "t")]);
        let sent = Row::sent("mine", &crate::prompts::Draft::default(), Time(2));
        chat.rows.live.push(Arc::new(sent));
        let kept = keep(&chat);
        assert_eq!((kept.rows.len(), kept.stretch.is_some()), (1, true));
    }

    #[test]
    fn an_unknown_form_does_not_read() {
        let kept = keep(&chat(vec![reply(1, "t")]));
        let mut value = serde_json::to_value(kept).unwrap();
        value["rows"][0]["later"] = true.into();
        serde_json::from_value::<KeptChat>(value).unwrap_err();
    }
}
