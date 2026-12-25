//! Pages of a conversation.

use std::ops::ControlFlow;

use paseo_core::timeline::Part;
use paseo_protocol::{
    AgentTimelineCursor, FetchAgentTimelineRequestMessage,
    FetchAgentTimelineRequestMessageDirection as Asked, FetchAgentTimelineResponseMessage,
    FetchAgentTimelineResponseMessagePayload as Answered,
    FetchAgentTimelineResponseMessagePayloadDirection as Direction,
    FetchAgentTimelineResponseMessagePayloadProjection,
    FetchAgentTimelineResponseMessagePayloadWindow as PageWindow, SessionOutboundMessage,
};

use super::outbox::{Outbox, TooLarge};
use super::provider_requests::Form;
use super::server_info::session;
use super::written::{LONGEST_TEXT, Written};
use super::{Daemon, describe_agent};
use crate::agents::Reading;

/// Entries in a page when the client does not say.
const PAGE: usize = 200;

pub async fn answer(daemon: &Daemon, request: FetchAgentTimelineRequestMessage, outbox: &Outbox) {
    let empty = empty(&request);
    let (page, entries) = read(daemon, request, empty.clone(), outbox.form).await;
    give(outbox, page, entries, empty).await;
}

/// Sends the page. If it is too large, the client gets the reason in its place.
async fn give(outbox: &Outbox, page: Answered, entries: Written, empty: Answered) {
    let agent = empty.agent_id.clone();
    let page = session(message(page));
    let Err(error) = outbox.offer_page(page, entries).await else {
        return;
    };
    match refusal(error, empty) {
        Some(refusal) => outbox.send(message(refusal)).await,
        None => tracing::error!(
            agent,
            at_least = error.letters,
            "a page of a conversation is so large that the client gets no answer, as in Paseo"
        ),
    }
}

fn refusal(error: TooLarge, empty: Answered) -> Option<Answered> {
    (error.letters <= LONGEST_TEXT).then(|| Answered {
        error: Some(error.to_string()),
        ..empty
    })
}

fn message(payload: Answered) -> SessionOutboundMessage {
    SessionOutboundMessage::FetchAgentTimelineResponse(Box::new(
        FetchAgentTimelineResponseMessage {
            r#type: Default::default(),
            payload,
        },
    ))
}

fn asked(request: &FetchAgentTimelineRequestMessage) -> Asked {
    request.direction.unwrap_or(match request.cursor {
        Some(_) => Asked::After,
        None => Asked::Tail,
    })
}

/// The answer without a page.
fn empty(request: &FetchAgentTimelineRequestMessage) -> Answered {
    Answered {
        request_id: request.request_id.clone(),
        agent_id: request.agent_id.clone(),
        agent: None,
        direction: match asked(request) {
            Asked::Tail => Direction::Tail,
            Asked::After => Direction::After,
            Asked::Before => Direction::Before,
        },
        projection: FetchAgentTimelineResponseMessagePayloadProjection::Projected,
        epoch: String::new(),
        reset: false,
        stale_cursor: false,
        gap: false,
        window: PageWindow {
            min_seq: 0,
            max_seq: 0,
            next_seq: 0,
        },
        start_cursor: None,
        end_cursor: None,
        has_older: false,
        has_newer: false,
        merge_window: request.merge_window.filter(|merge| *merge),
        entries: vec![],
        retirements: None,
        active_segment_start_seq: None,
        error: None,
    }
}

async fn read(
    daemon: &Daemon,
    request: FetchAgentTimelineRequestMessage,
    mut payload: Answered,
    form: Form,
) -> (Answered, Written) {
    let rewinds = form.rewinds;
    let mut entries = Written::new(form.rows);
    let mut fits = Ok(());
    let seq = request
        .cursor
        .as_ref()
        .map(|cursor| u64::try_from(cursor.seq).unwrap_or(0));
    let part = match asked(&request) {
        Asked::Tail => Part::Latest,
        Asked::After => Part::After(seq.unwrap_or(0)),
        Asked::Before => Part::Before(seq.unwrap_or(u64::MAX)),
    };
    let epoch = request.cursor.as_ref().map(|cursor| cursor.epoch.as_str());
    let limit = request
        .limit
        .map_or(PAGE, |limit| usize::try_from(limit).unwrap_or(0));
    match daemon
        .agents
        .read_out(
            &request.agent_id,
            part,
            epoch,
            limit,
            request.whole_turns == Some(true),
            rewinds,
            |entry| match entries.add(&entry) {
                Ok(goes_on) => goes_on,
                Err(error) => {
                    fits = Err(error);
                    ControlFlow::Break(())
                }
            },
        )
        .await
    {
        Err(error) => {
            payload.error = Some(error.to_string());
            // It can fail in the middle of the page.
            entries = Written::default();
        }
        Ok(Reading { agent, page: found }) => {
            // Conversations are far shorter than the largest number.
            let number = |seq: u64| i64::try_from(seq).unwrap_or(i64::MAX);
            let cursor = |seq: Option<u64>| {
                seq.map(|seq| AgentTimelineCursor {
                    epoch: found.epoch.clone(),
                    seq: number(seq),
                })
            };
            payload.agent = Some(describe_agent::agent(&agent));
            payload.reset = found.stale || found.gap;
            payload.stale_cursor = found.stale;
            payload.gap = found.gap;
            payload.window = PageWindow {
                min_seq: i64::from(found.next_seq > 1),
                max_seq: number(found.next_seq - 1),
                next_seq: number(found.next_seq),
            };
            payload.start_cursor = cursor(found.start_seq);
            payload.end_cursor = cursor(found.end_seq);
            payload.has_older = found.has_older;
            payload.has_newer = found.has_newer;
            let retirements = found.retirements.iter().map(describe_agent::same_form);
            payload.retirements = rewinds.then(|| retirements.filter_map(Result::ok).collect());
            payload.active_segment_start_seq = Some(number(found.segment_start));
            if let Err(error) = fits {
                tracing::error!(%error, "a conversation does not fit the protocol");
                payload.error = Some("The conversation cannot be read".into());
                entries = Written::default();
            }
            payload.epoch = found.epoch;
        }
    }
    (payload, entries)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::outbox::{Inbox, Outgoing};
    use super::super::provider_requests::Form;
    use super::super::sessions::Session;
    use super::super::wire;
    use super::*;
    use crate::updates::Updates;

    fn request() -> FetchAgentTimelineRequestMessage {
        serde_json::from_value(json!({
            "type": "fetch_agent_timeline_request", "agentId": "a", "requestId": "r",
            "direction": "before", "cursor": { "epoch": "e", "seq": 9 }, "mergeWindow": true,
        }))
        .unwrap()
    }

    fn page(text: String) -> (Answered, Written) {
        let row = json!({
            "provider": "mock", "item": { "type": "assistant_message", "text": text },
            "timestamp": "t", "seqStart": 1, "seqEnd": 1, "sourceSeqRanges": [], "collapsed": [],
        });
        let mut entries = Written::default();
        let goes_on = entries.add(&serde_json::from_value(row).unwrap());
        assert!(goes_on.unwrap().is_continue());
        let page = Answered {
            epoch: "e".into(),
            has_older: true,
            ..empty(&request())
        };
        (page, entries)
    }

    fn heard(inbox: &mut Inbox) -> Option<Value> {
        match inbox.queue.try_recv() {
            Ok(Outgoing::Page(mut page)) => {
                let mut frame: Value = serde_json::from_slice(&page.take().whole()).unwrap();
                Some(frame["message"]["payload"].take())
            }
            Ok(Outgoing::Text(mut text)) => {
                let mut frame: Value = serde_json::from_str(&text.take()).unwrap();
                Some(frame["message"]["payload"].take())
            }
            _ => None,
        }
    }

    #[tokio::test]
    async fn a_client_learns_that_a_page_is_too_large() {
        let session = Session::of("c");
        let (outbox, mut inbox) = Outbox::new(&Updates::default(), session, Form::default());
        let empty = empty(&request());

        let (small, entries) = page("hi".into());
        give(&outbox, small, entries, empty.clone()).await;
        assert_eq!(
            heard(&mut inbox).unwrap()["entries"][0]["item"]["text"],
            "hi"
        );
        assert!(heard(&mut inbox).is_none());

        let (large, entries) = page("a".repeat(wire::LARGEST));
        give(&outbox, large, entries, empty.clone()).await;
        // What Paseo 0.22.4 sends.
        let expected = json!({
            "requestId": "r", "agentId": "a", "agent": null, "direction": "before",
            "projection": "projected", "epoch": "", "reset": false, "staleCursor": false,
            "gap": false, "window": { "minSeq": 0, "maxSeq": 0, "nextSeq": 0 },
            "startCursor": null, "endCursor": null, "hasOlder": false, "hasNewer": false,
            "mergeWindow": true, "entries": [], "error": "Logical message too large",
        });
        assert_eq!(heard(&mut inbox).unwrap(), expected);
        assert!(heard(&mut inbox).is_none());
    }

    #[test]
    fn a_page_that_paseo_cannot_write_gets_no_answer() {
        let refused = |letters| refusal(TooLarge { letters }, empty(&request())).is_some();
        assert!(refused(LONGEST_TEXT));
        assert!(!refused(LONGEST_TEXT + 1));
    }
}
