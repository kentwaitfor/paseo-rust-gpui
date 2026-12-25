//! How far the making of an agent or a workspace came.

use paseo_protocol::{
    CreationSnapshotKind, CreationSubscribeRequest, CreationSubscribeRequestKind,
    CreationSubscribeResponse, CreationSubscribeResponsePayload, SessionOutboundMessage,
};
use uuid::Uuid;

use crate::connections::Daemon;
use crate::connections::outbox::Outbox;

/// How far a creation came, for a client that lost the answer to it.
pub async fn answer(
    daemon: &Daemon,
    request: CreationSubscribeRequest,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let kind = match request.kind {
        CreationSubscribeRequestKind::Workspace => CreationSnapshotKind::Workspace,
        CreationSubscribeRequestKind::Agent => CreationSnapshotKind::Agent,
    };
    let key = request.idempotency_key;
    let found = daemon.creations.find(daemon.makers(), kind, &key).await;
    let (snapshot, error) = match found {
        Ok(snapshot) => (snapshot, None),
        Err(error) => (None, Some(error.to_string())),
    };
    let wanted = error.is_none() && request.subscribe != Some(false);
    let subscription_id = wanted.then(|| Uuid::new_v4().to_string());
    if let Some(id) = &subscription_id {
        outbox.follow_creation(id.clone(), kind, key);
    }
    let payload = CreationSubscribeResponsePayload {
        request_id: request.request_id,
        subscription_id,
        snapshot,
        error,
    };
    SessionOutboundMessage::CreationSubscribeResponse(Box::new(CreationSubscribeResponse {
        r#type: Default::default(),
        payload,
    }))
}
