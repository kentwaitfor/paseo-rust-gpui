//! The daemon itself, its settings and its clients.

use std::sync::Arc;

use paseo_protocol::{DaemonFrame, SessionInboundMessage as Request, SessionOutboundMessage};
use paseo_terminals::Id;

use super::{Reply, failed, not_done};
use crate::connections::outbox::Outbox;
use crate::connections::server_info::{self, session, status};
use crate::connections::{Daemon, diagnostics, password_requests, settings, voice};
use crate::lifecycle::Notice;

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    text: &str,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    Ok(match request {
        Request::GetDaemonConfigRequest(request) => {
            let answer = settings::get(daemon, *request).map(session);
            answer.unwrap_or_else(|error| not_done(text, &error)).into()
        }
        Request::SetDaemonConfigRequest(request) => {
            let answer = settings::change(daemon, *request).await.map(session);
            answer.unwrap_or_else(|error| not_done(text, &error)).into()
        }
        Request::DaemonAuthPasswordSetRequest(request) => {
            let changed = password_requests::change(daemon, *request, outbox).await;
            let frame = changed.map(session);
            let frame = frame.unwrap_or_else(|e| failed(text, e.code(), e.to_string()));
            frame.into()
        }
        Request::DiagnosticsRequest(request) => {
            diagnostics::answer(daemon, *request, outbox).await.into()
        }
        Request::ClientHeartbeat(presence) => {
            let terminal = presence.focused_terminal_id.clone().flatten();
            let looks_at = terminal.filter(|_| presence.app_visible);
            outbox.see(*presence);
            if let Some(terminal) = looks_at {
                daemon.terminals.seen(&Id::new(&terminal));
            }
            Reply::Nothing
        }
        Request::SetVoiceMode(request) => voice::switch(*request).into(),
        Request::Ping(request) => server_info::pong(*request).into(),
        Request::DaemonGetStatusRequest(request) => {
            let providers = request.include_providers != Some(false);
            let details = server_info::details(daemon, request.request_id, providers);
            SessionOutboundMessage::DaemonGetStatusResponse(Box::new(details)).into()
        }
        Request::RestartServerRequest(request) => {
            let reason = request.reason.filter(|reason| !reason.trim().is_empty());
            let reason = reason.map(|reason| ("reason", reason));
            let heard = noted("restart_requested", request.request_id, reason, outbox);
            outbox.frame(heard).await;
            Notice::Restart.send();
            Reply::Nothing
        }
        Request::ShutdownServerRequest(request) => {
            let heard = noted("shutdown_requested", request.request_id, None, outbox);
            outbox.frame(heard).await;
            Notice::Stop.send();
            Reply::Nothing
        }
        other => return Err(other),
    })
}

/// Tells the client that its request about the daemon itself was heard.
fn noted(
    what: &str,
    request_id: String,
    reason: Option<(&str, String)>,
    outbox: &Outbox,
) -> DaemonFrame {
    let client = ("clientId", outbox.session.client.clone());
    let fields = [Some(client), reason, Some(("requestId", request_id))];
    let fields = fields.into_iter().flatten();
    status(
        what,
        fields
            .map(|(name, value)| (name.into(), value.into()))
            .collect(),
    )
}
