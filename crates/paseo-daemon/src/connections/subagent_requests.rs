//! Requests about the helpers that an agent's provider started by itself.

use paseo_core::agents::subagents::Selection;
use paseo_core::timeline::{Entry, Part};
use paseo_protocol::{
    AgentTimelineCursor, ProviderSubagentListRequestMessage, ProviderSubagentListResponseMessage,
    ProviderSubagentListResponseMessagePayload, ProviderSubagentTimelineRequestMessage,
    ProviderSubagentTimelineRequestMessageDirection as Asked,
    ProviderSubagentTimelineResponseMessage, ProviderSubagentTimelineResponseMessagePayload,
    ProviderSubagentTimelineResponseMessagePayloadDirection as Direction,
    ProviderSubagentTimelineResponseMessagePayloadProjection as Projection,
    ProviderSubagentTimelineResponseMessagePayloadRowsItem as Row,
    ProviderSubagentTimelineResponseMessagePayloadWindow as Window, ProviderSubagentUpdateMessage,
    ProviderSubagentUpdateMessagePayload as News, ProviderSubagentUpdateMessagePayloadRemove,
    ProviderSubagentUpdateMessagePayloadTimeline, ProviderSubagentUpdateMessagePayloadUpsert,
    ProviderSubagentsArchiveRequestMessage, ProviderSubagentsArchiveResponseMessage,
    ProviderSubagentsArchiveResponseMessagePayload,
    ProviderSubagentsArchiveResponseMessagePayloadArchivedItem as Archived,
    SessionOutboundMessage as Answer,
};
use serde_json::json;

use super::Daemon;
use super::describe_agent::same_form;
use super::provider_requests::SubagentForm;
use crate::agents::{SubagentReading, now};
use crate::updates::{SubagentNews, SubagentUpdate};

/// Entries in a page when the client does not say.
const PAGE: usize = 200;
const UPGRADE: &str = "Please upgrade the Paseo app to view this subagent conversation.";

pub async fn list(daemon: &Daemon, request: ProviderSubagentListRequestMessage) -> Answer {
    let archived_too = request.include_archived == Some(true);
    let agent = request.parent_agent_id;
    let (subagents, error) = match daemon.agents.subagents(&agent, archived_too).await {
        Ok(found) => match found.iter().map(same_form).collect() {
            Ok(subagents) => (subagents, None),
            Err(error) => (vec![], Some(unreadable(&error))),
        },
        Err(error) => (vec![], Some(error.to_string())),
    };
    Answer::AgentProviderSubagentsListResponse(Box::new(ProviderSubagentListResponseMessage {
        r#type: Default::default(),
        payload: ProviderSubagentListResponseMessagePayload {
            request_id: request.request_id,
            parent_agent_id: agent,
            subagents,
            error,
        },
    }))
}

/// Puts away the helpers that are done.
pub async fn archive(daemon: &Daemon, request: ProviderSubagentsArchiveRequestMessage) -> Answer {
    let selection = Selection {
        ids: request.subagent_ids,
        parent: request.parent_subagent_id,
    };
    let agent = request.parent_agent_id;
    let (done, error) = match daemon.agents.archive_subagents(&agent, &selection).await {
        Ok(done) => (done, None),
        Err(error) => (Default::default(), Some(error.to_string())),
    };
    let archived = done.all.into_iter().filter_map(|about| {
        Some(Archived {
            subagent_id: about.id,
            archived_at: about.archived_at?,
        })
    });
    Answer::AgentProviderSubagentsArchiveResponse(Box::new(
        ProviderSubagentsArchiveResponseMessage {
            r#type: Default::default(),
            payload: ProviderSubagentsArchiveResponseMessagePayload {
                request_id: request.request_id,
                parent_agent_id: agent,
                archived: archived.collect(),
                skipped_ids: done.skipped,
                error,
            },
        },
    ))
}

/// A part of what a helper said.
pub async fn timeline(
    daemon: &Daemon,
    request: ProviderSubagentTimelineRequestMessage,
    form: SubagentForm,
) -> Answer {
    let cursor = request.cursor.as_ref();
    let seq = cursor.map(|cursor| u64::try_from(cursor.seq).unwrap_or(0));
    let asked = request.direction.unwrap_or(match seq {
        Some(_) => Asked::After,
        None => Asked::Tail,
    });
    let (direction, part, usual) = match asked {
        Asked::Tail => (Direction::Tail, Part::Latest, PAGE),
        Asked::Before => {
            let part = Part::Before(seq.unwrap_or(u64::MAX));
            (Direction::Before, part, PAGE)
        }
        Asked::After => (Direction::After, Part::After(seq.unwrap_or(0)), 0),
    };
    let limit = request.limit;
    let limit = limit.map_or(usual, |limit| usize::try_from(limit).unwrap_or(0));
    let epoch = cursor.map(|cursor| cursor.epoch.as_str());
    let (agent, helper) = (&request.parent_agent_id, &request.subagent_id);
    let read = daemon
        .agents
        .read_subagent(agent, helper, part, epoch, limit);
    let mut payload = ProviderSubagentTimelineResponseMessagePayload {
        request_id: request.request_id.clone(),
        parent_agent_id: agent.clone(),
        subagent_id: helper.clone(),
        provider: None,
        direction,
        epoch: String::new(),
        projection: None,
        start_cursor: None,
        end_cursor: None,
        reset: false,
        stale_cursor: false,
        gap: false,
        window: Window {
            min_seq: 0,
            max_seq: 0,
            next_seq: 0,
        },
        has_older: false,
        has_newer: false,
        descriptor: Some(None),
        rows: vec![],
        error: None,
    };
    match read.await {
        Ok(found) => {
            let empty = payload.clone();
            if let Err(error) = fill(&mut payload, found, form) {
                payload = empty;
                payload.error = Some(unreadable(&error));
            }
        }
        Err(error) => payload.error = Some(error.to_string()),
    }
    Answer::AgentProviderSubagentsTimelineGetResponse(Box::new(
        ProviderSubagentTimelineResponseMessage {
            r#type: Default::default(),
            payload,
        },
    ))
}

fn fill(
    payload: &mut ProviderSubagentTimelineResponseMessagePayload,
    found: SubagentReading,
    form: SubagentForm,
) -> serde_json::Result<()> {
    let SubagentReading { about, page } = found;
    let last = number(page.next_seq - 1);
    let cursor = |seq: Option<u64>| {
        let epoch = page.epoch.clone();
        Some(seq.map(|seq| AgentTimelineCursor {
            epoch,
            seq: number(seq),
        }))
    };
    payload.start_cursor = cursor(page.start_seq);
    payload.end_cursor = cursor(page.end_seq);
    payload.projection = Some(Projection::Projected);
    payload.reset = page.stale || page.gap;
    payload.stale_cursor = page.stale;
    payload.gap = page.gap;
    payload.window = Window {
        min_seq: last.min(1),
        max_seq: last,
        next_seq: number(page.next_seq),
    };
    payload.descriptor = Some(Some(same_form(&about)?));
    payload.provider = Some(about.provider);
    if form.conversations {
        payload.has_older = page.has_older;
        payload.has_newer = page.has_newer;
        payload.rows = page.entries.iter().map(row).collect::<Result<_, _>>()?;
    } else {
        payload.rows = vec![Row {
            item: same_form(&json!({ "type": "assistant_message", "text": UPGRADE }))?,
            timestamp: now(),
            seq: last,
            seq_start: None,
            seq_end: None,
            source_seq_ranges: None,
        }];
    }
    payload.epoch = page.epoch;
    Ok(())
}

fn row(entry: &Entry) -> serde_json::Result<Row> {
    Ok(Row {
        item: same_form(&entry.item)?,
        timestamp: entry.timestamp.clone(),
        seq: number(entry.seq_end),
        seq_start: Some(number(entry.seq_start)),
        seq_end: Some(number(entry.seq_end)),
        source_seq_ranges: Some(same_form(&entry.source_seq_ranges)?),
    })
}

/// News of a update. `None` if the client does not know such news.
pub fn update(
    update: &SubagentUpdate,
    subscription_id: Option<String>,
    form: SubagentForm,
) -> serde_json::Result<Option<Answer>> {
    let parent_agent_id = update.agent.clone();
    let subagent_id = update.id.clone();
    let payload = match &update.news {
        SubagentNews::Described(about) if form.archive || about.archived_at.is_none() => {
            News::Upsert(Box::new(ProviderSubagentUpdateMessagePayloadUpsert {
                subscription_id,
                kind: Default::default(),
                subagent: same_form(about)?,
            }))
        }
        SubagentNews::Described(_) | SubagentNews::Removed => {
            News::Remove(Box::new(ProviderSubagentUpdateMessagePayloadRemove {
                subscription_id,
                kind: Default::default(),
                parent_agent_id,
                subagent_id,
            }))
        }
        SubagentNews::Row { .. } if !form.conversations => return Ok(None),
        SubagentNews::Row {
            provider,
            item,
            at,
            seq,
            epoch,
        } => News::Timeline(Box::new(ProviderSubagentUpdateMessagePayloadTimeline {
            subscription_id,
            kind: Default::default(),
            parent_agent_id,
            subagent_id,
            provider: provider.clone(),
            item: same_form(item)?,
            timestamp: at.clone(),
            seq: number(*seq),
            epoch: epoch.clone(),
        })),
    };
    Ok(Some(Answer::AgentProviderSubagentsUpdate(Box::new(
        ProviderSubagentUpdateMessage {
            r#type: Default::default(),
            payload,
        },
    ))))
}

/// Conversations are far shorter than the largest number.
fn number(seq: u64) -> i64 {
    i64::try_from(seq).unwrap_or(i64::MAX)
}

fn unreadable(error: &serde_json::Error) -> String {
    tracing::error!(%error, "a helper does not fit the protocol");
    "The helper cannot be read".into()
}
