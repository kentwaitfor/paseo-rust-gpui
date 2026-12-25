//! Rows of a conversation that not every client knows. Paseo leaves them out for the others.

use paseo_protocol::{
    AgentStreamEventPayload, AgentTimelineItemPayload as Item,
    ProviderSubagentUpdateMessagePayload, SessionOutboundMessage as Answer,
};

use super::provider_requests::Rows;

impl Rows {
    /// Takes the unknown rows out of a message. `false` if nothing is left of it.
    pub fn fit(self, message: &mut Answer) -> bool {
        match message {
            Answer::AgentStream(news) => match &news.payload.event {
                AgentStreamEventPayload::Timeline(row) => self.know(&row.item),
                _ => true,
            },
            Answer::FetchAgentTimelineResponse(answer) => {
                // The numbers around the rows stay, because the client asks on from there.
                answer.payload.entries.retain(|row| self.know(&row.item));
                true
            }
            Answer::AgentProviderSubagentsTimelineGetResponse(answer) => {
                answer.payload.rows.retain(|row| self.know(&row.item));
                true
            }
            Answer::AgentProviderSubagentsUpdate(news) => match &news.payload {
                ProviderSubagentUpdateMessagePayload::Timeline(row) => self.know(&row.item),
                _ => true,
            },
            _ => true,
        }
    }

    pub fn know(self, item: &Item) -> bool {
        match item {
            Item::Notification(_) => self.notifications,
            Item::Plugin(_) => self.plugins,
            Item::ProviderSwitch(_) => self.provider_switches,
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn message(value: Value) -> Answer {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_client_gets_only_the_rows_that_it_knows() {
        let notification =
            json!({ "type": "notification", "level": "warning", "message": "careful" });
        let reply = json!({ "type": "assistant_message", "text": "hi" });
        let news = |item: &Value| {
            message(json!({ "type": "agent_stream", "payload": {
                "agentId": "a", "timestamp": "t",
                "event": { "type": "timeline", "provider": "mock", "item": item },
            } }))
        };
        let knows = Rows {
            notifications: true,
            ..Rows::default()
        };
        assert!(knows.fit(&mut news(&notification)));
        assert!(!Rows::default().fit(&mut news(&notification)));
        assert!(Rows::default().fit(&mut news(&reply)));

        let row = |seq: u64, item: &Value| {
            json!({
                "provider": "mock", "item": item, "timestamp": "t", "seqStart": seq, "seqEnd": seq,
                "sourceSeqRanges": [], "collapsed": [],
            })
        };
        let mut page = message(
            json!({ "type": "fetch_agent_timeline_response", "payload": {
            "requestId": "r", "agentId": "a", "agent": null, "direction": "tail",
            "projection": "projected", "epoch": "e", "reset": false, "staleCursor": false,
            "gap": false, "window": { "minSeq": 1, "maxSeq": 2, "nextSeq": 3 },
            "startCursor": null, "endCursor": { "epoch": "e", "seq": 2 }, "hasOlder": false,
            "hasNewer": false, "error": null,
            "entries": [row(1, &reply), row(2, &notification)],
        } }),
        );
        assert!(Rows::default().fit(&mut page));
        let page = serde_json::to_value(page).unwrap()["payload"].take();
        assert_eq!(page["entries"].as_array().unwrap().len(), 1);
        assert_eq!(
            (&page["window"]["maxSeq"], &page["endCursor"]["seq"]),
            (&json!(2), &json!(2))
        );
    }
}
