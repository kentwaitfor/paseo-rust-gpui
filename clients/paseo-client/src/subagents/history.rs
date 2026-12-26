//! What a subagent of a provider said and did. It is loaded when somebody opens it.

use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::{
    AgentStreamEventPayload as Event, AgentStreamEventPayloadTimeline as Told,
    AgentStreamEventPayloadTurnCanceled as TurnCanceled,
    AgentStreamEventPayloadTurnCompleted as TurnCompleted,
    AgentStreamEventPayloadTurnFailed as TurnFailed, AgentTimelineCursor as Cursor,
    AgentTimelineEntryPayload as Entry, AgentTimelineEntryPayloadSourceSeqRangesItem as Range,
    FetchAgentTimelineResponseMessagePayloadDirection as PageDirection,
    FetchAgentTimelineResponseMessagePayloadProjection as Projection,
    FetchAgentTimelineResponseMessagePayloadWindow as Window,
    ProviderSubagentDescriptorPayload as Said, ProviderSubagentDescriptorPayloadStatus as Status,
    ProviderSubagentTimelineRequestMessage as Request,
    ProviderSubagentTimelineRequestMessageDirection as Direction,
    ProviderSubagentTimelineResponseMessagePayload as Answer,
    ProviderSubagentTimelineResponseMessagePayloadDirection as AnswerDirection,
    ProviderSubagentTimelineResponseMessagePayloadRowsItem as AnswerRow,
    ProviderSubagentUpdateMessagePayloadTimeline as News,
};

use crate::chat::{Live, LiveEvent, Page, PageContext, Place, Running, Time};
use crate::chats::{Load, OpenChat};
use crate::questions::Question;

/// How many rows a page should have.
const PAGE: i64 = 40;
/// How long older rows may take. The user waits for them at the top of the chat.
const PATIENCE_FOR_OLDER: Duration = Duration::from_secs(10);

/// Which subagent it is. Its own ID only means something together with that of the agent.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SubagentKey {
    pub agent: String,
    pub id: String,
}

#[derive(Debug, Clone, Default)]
pub(super) struct History {
    pub shown: Arc<OpenChat>,
    /// The newest row that the daemon told of, also if some before it are missing.
    last: i64,
    /// Rows are missing, so the newest ones have to be asked for again.
    pub is_incomplete: bool,
}

impl SubagentKey {
    pub(super) fn newest(&self) -> Question {
        self.question(Direction::Tail, None).into()
    }

    pub(super) fn before(&self, place: &Place) -> Question {
        let cursor = Cursor {
            epoch: place.epoch.to_string(),
            seq: place.seq,
        };
        let mut question = Question::from(self.question(Direction::Before, Some(cursor)));
        question.patience = Some(PATIENCE_FOR_OLDER);
        question
    }

    fn question(&self, direction: Direction, cursor: Option<Cursor>) -> Request {
        Request {
            r#type: Default::default(),
            parent_agent_id: self.agent.clone(),
            subagent_id: self.id.clone(),
            request_id: String::new(),
            direction: Some(direction),
            cursor,
            limit: Some(PAGE),
        }
    }
}

impl History {
    /// Where older rows begin, if there are any.
    pub fn older(&self) -> Option<Place> {
        let own = self.shown.chat.coverage.as_ref()?;
        self.shown.has_older.then(|| Place {
            epoch: own.epoch.clone(),
            seq: own.start,
        })
    }

    pub fn load_older(&mut self, load: Load) {
        Arc::make_mut(&mut self.shown).older = load;
    }

    /// Takes in a page that the daemon answered with. `said` is what is known of the subagent.
    pub fn take(&mut self, answer: &Answer, said: Option<&Said>) {
        let Some(page) = page_of(answer) else {
            return;
        };
        let open = Arc::make_mut(&mut self.shown);
        let old = open.chat.coverage.as_ref().map(|own| own.epoch.clone());
        let context = PageContext {
            is_reload: old.is_none(),
            sending: &[],
            running: match said.map(|said| said.status) {
                Some(Status::Running) => Running::Unnamed,
                _ => Running::None,
            },
        };
        let taken = open.chat.take(&page, context);
        open.is_synced = true;
        open.has_older = taken.has_older.unwrap_or(open.has_older);
        let end = open.chat.coverage.as_ref().map_or(0, |own| own.end);
        self.is_incomplete = taken.missing_after.is_some() && (page.has_newer || self.last > end);
        let is_same = old.is_some_and(|old| *old == *page.epoch) && !page.reset;
        self.last = if is_same { self.last.max(end) } else { end };
        self.end(said);
    }

    /// Takes in a row that the daemon told of.
    pub fn hear(&mut self, news: &News, said: Option<&Said>) {
        let own = self.shown.chat.coverage.as_ref();
        if own.is_some_and(|own| *own.epoch != *news.epoch) || news.seq <= self.last {
            return;
        }
        self.last = news.seq;
        let event = Event::Timeline(Box::new(Told {
            r#type: Default::default(),
            provider: news.provider.clone(),
            turn_id: None,
            item: news.item.clone(),
            turn_metrics: None,
        }));
        let live = Live {
            event: LiveEvent::Agent(event),
            place: Some(Place {
                epoch: news.epoch.as_str().into(),
                seq: news.seq,
            }),
            time: Time::parse(&news.timestamp).unwrap_or_default(),
        };
        let open = Arc::make_mut(&mut self.shown);
        // A chat without a single row is no beginning that something could be missing after.
        let heard = open.chat.hear(&live, open.chat.coverage.is_some());
        self.is_incomplete |= heard.missing_after.is_some();
        self.end(said);
    }

    /// Nothing more comes in once the subagent is done.
    pub fn end(&mut self, said: Option<&Said>) {
        let Some((said, event)) = said.and_then(|said| Some((said, end_of(said)?))) else {
            return;
        };
        let live = Live {
            event: LiveEvent::Agent(event),
            place: None,
            time: Time::parse(&said.updated_at).unwrap_or_default(),
        };
        let open = Arc::make_mut(&mut self.shown);
        open.chat.hear(&live, open.is_synced);
    }
}

/// How the last turn of a subagent ended. `None` as long as it works.
fn end_of(said: &Said) -> Option<Event> {
    let provider = said.provider.clone();
    let event = match said.status {
        Status::Running => return None,
        Status::Failed => Event::TurnFailed(Box::new(TurnFailed {
            r#type: Default::default(),
            provider,
            turn_id: None,
            error: "Subagent failed".into(),
            code: None,
            diagnostic: None,
        })),
        Status::Canceled => Event::TurnCanceled(Box::new(TurnCanceled {
            r#type: Default::default(),
            provider,
            turn_id: None,
            reason: "canceled".into(),
            next_turn_pending: None,
        })),
        Status::Completed => Event::TurnCompleted(Box::new(TurnCompleted {
            r#type: Default::default(),
            provider,
            turn_id: None,
            usage: None,
            metrics: None,
            next_turn_pending: None,
        })),
    };
    Some(event)
}

/// The answer as a page of a chat. `None` if it does not say whose it is.
fn page_of(answer: &Answer) -> Option<Page> {
    let said = answer.descriptor.iter().flatten().next();
    let provider = answer.provider.as_ref();
    let provider = provider.or_else(|| said.map(|said| &said.provider))?;
    let entries: Vec<_> = answer
        .rows
        .iter()
        .map(|row| entry_of(row, provider))
        .collect();
    let at = |seq| Cursor {
        epoch: answer.epoch.clone(),
        seq,
    };
    let first = entries.iter().map(|entry| entry.seq_start).min().map(at);
    let last = entries.iter().map(|entry| entry.seq_end).max().map(at);
    Some(Page {
        request_id: answer.request_id.clone(),
        agent_id: answer.subagent_id.clone(),
        agent: None,
        direction: match answer.direction {
            AnswerDirection::Tail => PageDirection::Tail,
            AnswerDirection::Before => PageDirection::Before,
            AnswerDirection::After => PageDirection::After,
        },
        projection: Projection::Projected,
        epoch: answer.epoch.clone(),
        reset: answer.reset,
        stale_cursor: answer.stale_cursor,
        gap: answer.gap,
        window: Window {
            min_seq: answer.window.min_seq,
            max_seq: answer.window.max_seq,
            next_seq: answer.window.next_seq,
        },
        start_cursor: answer.start_cursor.clone().flatten().or(first),
        end_cursor: answer.end_cursor.clone().flatten().or(last),
        has_older: answer.has_older,
        has_newer: answer.has_newer,
        merge_window: None,
        entries,
        retirements: None,
        active_segment_start_seq: None,
        error: answer.error.clone().filter(|error| !error.is_empty()),
    })
}

fn entry_of(row: &AnswerRow, provider: &str) -> Entry {
    let ranges = row.source_seq_ranges.iter().flatten();
    Entry {
        provider: provider.into(),
        item: row.item.clone(),
        turn_id: None,
        timestamp: row.timestamp.clone(),
        seq_start: row.seq_start.unwrap_or(row.seq),
        seq_end: row.seq_end.unwrap_or(row.seq),
        source_seq_ranges: ranges
            .map(|one| Range {
                start_seq: one.start_seq,
                end_seq: one.end_seq,
            })
            .collect(),
        collapsed: Vec::new(),
        turn_metrics: None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const TIME: &str = "2026-01-01T00:00:00.000Z";

    fn said(status: &str) -> Said {
        serde_json::from_value(json!({
            "id": "child",
            "parentAgentId": "agent",
            "provider": "mock",
            "title": null,
            "description": null,
            "status": status,
            "createdAt": TIME,
            "updatedAt": TIME,
            "toolCallId": null,
        }))
        .unwrap()
    }

    fn reply(seq: i64) -> Value {
        json!({ "type": "assistant_message", "text": format!("Reply {seq}\n\n"), "messageId": seq.to_string() })
    }

    /// The newest rows up to `last`, or those before a place if there is a `direction` for it.
    fn page(direction: &str, first: i64, last: i64, latest: i64) -> Answer {
        let rows: Vec<_> = (first..=last)
            .map(|seq| json!({ "item": reply(seq), "timestamp": TIME, "seq": seq }))
            .collect();
        serde_json::from_value(json!({
            "requestId": "1",
            "parentAgentId": "agent",
            "subagentId": "child",
            "provider": "mock",
            "direction": direction,
            "epoch": "one",
            "reset": false,
            "staleCursor": false,
            "gap": false,
            "window": { "minSeq": 1, "maxSeq": latest, "nextSeq": latest + 1 },
            "hasOlder": first > 1,
            "hasNewer": last < latest,
            "rows": rows,
            "error": null,
        }))
        .unwrap()
    }

    fn news(epoch: &str, seq: i64) -> News {
        serde_json::from_value(json!({
            "kind": "timeline",
            "parentAgentId": "agent",
            "subagentId": "child",
            "provider": "mock",
            "item": reply(seq),
            "timestamp": TIME,
            "seq": seq,
            "epoch": epoch,
        }))
        .unwrap()
    }

    fn range(history: &History) -> (i64, i64) {
        let own = history.shown.chat.coverage.as_ref().unwrap();
        (own.start, own.end)
    }

    #[test]
    fn a_page_and_what_follows_it_make_one_history() {
        let running = said("running");
        let mut history = History::default();
        history.take(&page("tail", 5, 8, 8), Some(&running));
        assert!(history.shown.is_synced);
        history.hear(&news("one", 9), Some(&running));
        // Those are known, or belong to another history.
        history.hear(&news("one", 9), Some(&running));
        history.hear(&news("two", 10), Some(&running));
        assert_eq!(range(&history), (5, 9));
        let older = history.older().unwrap();
        assert_eq!((&*older.epoch, older.seq), ("one", 5));
        history.take(&page("before", 1, 4, 9), Some(&running));
        assert_eq!(range(&history), (1, 9));
        assert!(history.older().is_none());
        assert!(!history.is_incomplete);
    }

    #[test]
    fn a_gap_is_closed_by_the_newest_page() {
        let running = said("running");
        let mut history = History::default();
        history.take(&page("tail", 1, 2, 2), Some(&running));
        history.hear(&news("one", 5), Some(&running));
        assert!(history.is_incomplete);
        assert_eq!(range(&history), (1, 2));
        history.take(&page("tail", 1, 5, 5), Some(&running));
        assert!(!history.is_incomplete);
        assert_eq!(range(&history), (1, 5));
    }

    #[test]
    fn nothing_streams_once_the_subagent_is_done() {
        let mut history = History::default();
        history.take(&page("tail", 1, 1, 1), Some(&said("running")));
        history.hear(&news("one", 2), Some(&said("running")));
        assert!(!history.shown.chat.rows.live.is_empty());
        history.end(Some(&said("completed")));
        assert!(history.shown.chat.rows.live.is_empty());
        assert_eq!(range(&history), (1, 2));
    }

    #[test]
    fn a_page_without_a_provider_shows_nothing() {
        let mut answer = page("tail", 1, 1, 1);
        answer.provider = None;
        let mut history = History::default();
        history.take(&answer, None);
        assert!(!history.shown.is_synced);
        answer.descriptor = Some(Some(said("running")));
        history.take(&answer, None);
        assert!(history.shown.is_synced);
    }
}
