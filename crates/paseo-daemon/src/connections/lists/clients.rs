//! The clients of the daemon.

use paseo_protocol::{
    DaemonClientsListRequest, DaemonClientsListResponse, DaemonClientsListResponsePayload,
    SessionOutboundMessage,
};
use uuid::Uuid;

use crate::connections::Daemon;
use crate::connections::outbox::Outbox;

pub fn answer(
    daemon: &Daemon,
    request: DaemonClientsListRequest,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let programs = request.include_internal == Some(true);
    let follows = request.observe == Some(true);
    let id = follows.then(|| Uuid::new_v4().to_string());
    if let Some(id) = &id {
        outbox.follow_clients(id.clone(), programs);
    }
    let response = DaemonClientsListResponse {
        r#type: Default::default(),
        payload: DaemonClientsListResponsePayload {
            request_id: request.request_id,
            subscription_id: id,
            sessions: outbox.clients(daemon, programs),
        },
    };
    let response = Box::new(response);
    SessionOutboundMessage::DaemonClientsListResponse(response)
}
