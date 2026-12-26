//! Sets the password that clients need.

use paseo_protocol::{
    DaemonAuthPasswordSetRequest, DaemonAuthPasswordSetResponse,
    DaemonAuthPasswordSetResponsePayload, SessionOutboundMessage,
};

use super::Daemon;
use super::outbox::Outbox;
use crate::passwords::NotChanged;
use crate::updates::Update;

/// Everybody who came over a network has to come back with the new password, except whoever set it.
pub async fn change(
    daemon: &Daemon,
    request: DaemonAuthPasswordSetRequest,
    outbox: &Outbox,
) -> Result<SessionOutboundMessage, NotChanged> {
    let asker = &outbox.session;
    let from = (&*asker.id, asker.is_local());
    let (password, current) = (request.password, request.current_password);
    let is_set = password.is_some();
    let changed = daemon
        .passwords
        .change(password, current, from, &daemon.settings);
    let changed = changed.await?;
    let gone = match changed && is_set {
        true => daemon.sessions.cut_off(Some(&asker.id)),
        false => 0,
    };
    if changed {
        daemon.updates.publish(Update::Password);
    }
    Ok(SessionOutboundMessage::DaemonAuthPasswordSetResponse(
        Box::new(DaemonAuthPasswordSetResponse {
            r#type: Default::default(),
            payload: DaemonAuthPasswordSetResponsePayload {
                request_id: request.request_id,
                password_configured: is_set,
                // There are far fewer clients than the largest number.
                disconnected_session_count: i64::try_from(gone).unwrap_or(i64::MAX),
            },
        }),
    ))
}
