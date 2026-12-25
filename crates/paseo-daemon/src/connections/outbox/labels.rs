//! News of the labels that workspaces can have.

use paseo_core::workspaces::labels::Change;
use paseo_protocol::{
    DaemonFrame, SessionOutboundMessage, WorkspaceLabelUpdate, WorkspaceLabelUpdatePayload,
    WorkspaceLabelUpdatePayloadRemove, WorkspaceLabelUpdatePayloadUpsert,
};

use super::Outbox;
use crate::connections::label_requests::describe;
use crate::connections::server_info::session;
use crate::workspaces::LabelNews;

impl Outbox {
    /// `last` is the last change that the client has.
    pub fn follow_labels(&self, subscription: String, last: u64) {
        let mut wanted = self.wanted();
        self.make_room(&mut wanted.labels);
        wanted.labels.push((subscription, last));
    }

    pub(super) fn label(&self, news: &LabelNews) -> Vec<DaemonFrame> {
        let wanted = self.wanted();
        let followers = wanted.labels.iter().filter(|(_, last)| *last < news.seq);
        let message = |(id, _): &(String, u64)| {
            // Old clients have only one, so it needs no name.
            let id = self.form.old.is_none().then(|| id.clone());
            update(news.clone(), id)
        };
        followers.map(message).collect()
    }
}

fn update(news: LabelNews, subscription_id: Option<String>) -> DaemonFrame {
    let generation = news.count;
    let seq = i64::try_from(news.seq).unwrap_or(i64::MAX);
    let payload = match news.change {
        Change::Set { label, before } => {
            WorkspaceLabelUpdatePayload::Upsert(Box::new(WorkspaceLabelUpdatePayloadUpsert {
                subscription_id,
                kind: Default::default(),
                label: describe(label),
                previous_name: before,
                generation,
                seq,
            }))
        }
        Change::Gone(name) => {
            WorkspaceLabelUpdatePayload::Remove(Box::new(WorkspaceLabelUpdatePayloadRemove {
                subscription_id,
                kind: Default::default(),
                name,
                generation,
                seq,
            }))
        }
    };
    session(SessionOutboundMessage::WorkspaceLabelUpdate(Box::new(
        WorkspaceLabelUpdate {
            r#type: Default::default(),
            payload,
        },
    )))
}
