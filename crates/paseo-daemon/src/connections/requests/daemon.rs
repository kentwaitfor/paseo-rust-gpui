//! The daemon itself, its settings and its clients.

use std::sync::Arc;

use paseo_protocol::{
    DaemonFrame, LegacyListAvailableEditorsResponseMessage,
    LegacyListAvailableEditorsResponseMessagePayload, LegacyOpenInEditorResponseMessage,
    LegacyOpenInEditorResponseMessagePayload, SessionInboundMessage as Request,
    SessionOutboundMessage,
};
use paseo_terminals::Id;
use serde_json::json;

use super::{Reply, failed, not_done};
use crate::adapters::log_file::LogFile;
use crate::connections::outbox::Outbox;
use crate::connections::server_info::{self, session, status};
use crate::connections::{Daemon, diagnostics, pairing, password_requests, settings, voice};
use crate::lifecycle::{Notice, TerminalFate};

/// For clients from before the desktop app opened files itself.
const NO_EDITORS: &str =
    "Editor opening moved to the desktop app and is no longer supported by the daemon";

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
        Request::DaemonConfigReloadRequest(request) => {
            let answer = settings::reload(daemon, *request).await.map(session);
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
            let providers = match request.include_providers {
                Some(false) => vec![],
                _ => {
                    let again = request.force_refresh == Some(true);
                    let catalogs = daemon.agents.catalogs();
                    daemon.installations.present(catalogs, again).await
                }
            };
            match server_info::details(daemon, request.request_id, providers) {
                Ok(details) => {
                    SessionOutboundMessage::DaemonGetStatusResponse(Box::new(details)).into()
                }
                Err(error) => not_done(text, &error.to_string()).into(),
            }
        }
        Request::DaemonGetPairingOfferRequest(request) => {
            let answer = pairing::answer(daemon, *request).map(session);
            answer.unwrap_or_else(|error| not_done(text, &error)).into()
        }
        Request::ListAvailableEditorsRequest(request) => {
            SessionOutboundMessage::ListAvailableEditorsResponse(Box::new(
                LegacyListAvailableEditorsResponseMessage {
                    r#type: Default::default(),
                    payload: LegacyListAvailableEditorsResponseMessagePayload {
                        request_id: request.request_id,
                        editors: vec![],
                        error: Some(NO_EDITORS.into()),
                    },
                },
            ))
            .into()
        }
        Request::OpenInEditorRequest(request) => SessionOutboundMessage::OpenInEditorResponse(
            Box::new(LegacyOpenInEditorResponseMessage {
                r#type: Default::default(),
                payload: LegacyOpenInEditorResponseMessagePayload {
                    request_id: request.request_id,
                    error: Some(NO_EDITORS.into()),
                },
            }),
        )
        .into(),
        Request::RestartServerRequest(request) => {
            let reason = request.reason.filter(|reason| !reason.trim().is_empty());
            let noticed = reason.as_deref().map_or("client_restart_rpc", str::trim);
            let noticed = noticed.to_owned();
            let reason = reason.map(|reason| ("reason", reason));
            let heard = noted("restart_requested", request.request_id, reason, outbox);
            outbox.frame(heard).await;
            let terminals = match request.kill_terminals {
                Some(true) => TerminalFate::End,
                _ => TerminalFate::Stay,
            };
            dispatch(
                daemon,
                &Notice::Restart {
                    terminals,
                    reason: noticed,
                },
            );
            Reply::Nothing
        }
        Request::ShutdownServerRequest(request) => {
            let heard = noted("shutdown_requested", request.request_id, None, outbox);
            outbox.frame(heard).await;
            let terminals = match request.keep_terminals {
                Some(true) => TerminalFate::Stay,
                _ => TerminalFate::End,
            };
            dispatch(
                daemon,
                &Notice::Stop {
                    terminals,
                    reason: "client_shutdown_rpc".into(),
                },
            );
            Reply::Nothing
        }
        other => return Err(other),
    })
}

/// Writes to the log itself, because the supervisor may be busy.
fn dispatch(daemon: &Daemon, notice: &Notice) {
    notice.send();
    let line = json!({
        "level": "info",
        "time": format!("{:.3}", jiff::Timestamp::now()),
        "pid": std::process::id(),
        "name": "worker",
        "msg": "Lifecycle intent dispatched",
        "intent": notice,
    });
    LogFile::new(&daemon.home).write(format!("{line}\n").as_bytes());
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
