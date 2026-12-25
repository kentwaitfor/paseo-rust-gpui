//! The labels that workspaces can have.

use paseo_protocol::{
    SessionOutboundMessage, WorkspaceLabelListRequest, WorkspaceLabelListResponse,
    WorkspaceLabelListResponsePayload, WorkspaceLabelListResponsePayloadSync,
    WorkspaceLabelListResponsePayloadSyncMode as Mode,
    WorkspaceLabelListResponsePayloadSyncRemovalsItem as Removal,
};

use super::number;
use crate::connections::label_requests::describe;
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, subscription_id};

pub async fn answer(
    daemon: &Daemon,
    request: WorkspaceLabelListRequest,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let after = request.sync.as_ref().and_then(|sync| {
        let after = u64::try_from(sync.after_seq).ok()?;
        Some((sync.generation.as_str(), after))
    });
    let (news, generation, last) = daemon.workspaces.label_news(after).await;
    let subscription_id = request.subscribe.map(|wanted| {
        let id = subscription_id::new(wanted.subscription_id.as_deref());
        outbox.follow_labels(id.clone(), last);
        id
    });
    // As in Paseo, old clients do not get to know the name.
    let subscription_id = subscription_id.filter(|_| outbox.form.old.is_none());
    let gone = news.gone.into_iter();
    let gone = gone.map(|(name, seq)| Removal {
        name,
        seq: number(seq),
    });
    let response = WorkspaceLabelListResponse {
        r#type: Default::default(),
        payload: WorkspaceLabelListResponsePayload {
            request_id: request.request_id,
            subscription_id,
            labels: news.labels.into_iter().map(describe).collect(),
            sync: WorkspaceLabelListResponsePayloadSync {
                mode: match news.whole {
                    true => Mode::Snapshot,
                    false => Mode::Changes,
                },
                generation,
                head_seq: number(last),
                removals: gone.collect(),
            },
        },
    };
    SessionOutboundMessage::WorkspaceLabelListResponse(Box::new(response))
}
