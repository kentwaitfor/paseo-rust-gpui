//! The daemon itself, its settings and its clients.

use std::sync::Arc;

use paseo_protocol::{
    DaemonFrame, LegacyListAvailableEditorsResponseMessage,
    LegacyListAvailableEditorsResponseMessagePayload, LegacyOpenInEditorResponseMessage,
    LegacyOpenInEditorResponseMessagePayload, PushUnregisterResponse,
    PushUnregisterResponsePayload, SessionInboundMessage as Request, SessionOutboundMessage,
};
use paseo_terminals::Id;
use serde_json::json;

use super::{Reply, failed, not_done};
use crate::adapters::log_file::LogFile;
use crate::config::LogPlace;
use crate::connections::outbox::Outbox;
use crate::connections::server_info::{self, session, status};
use crate::connections::{
    Daemon, diagnostics, pairing, password_requests, settings, skill_requests, voice,
};
use crate::lifecycle::{Notice, TerminalFate};
use crate::skills::NotDone;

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
        Request::AgentSkillsGetStatusRequest(request) => done(
            text,
            skill_requests::status(daemon, request.request_id).await,
        ),
        Request::AgentSkillsReconcileRequest(request) => done(
            text,
            skill_requests::reconcile(daemon, request.request_id).await,
        ),
        Request::AgentSkillsUninstallRequest(request) => done(
            text,
            skill_requests::uninstall(daemon, request.request_id).await,
        ),
        Request::AgentSkillsSaveSelectionRequest(request) => {
            done(text, skill_requests::save(daemon, *request).await)
        }
        Request::AgentSkillsImportLegacySelectionRequest(request) => {
            done(text, skill_requests::import(daemon, *request).await)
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
            let phone = outbox.phone();
            noted_phone(
                text,
                phone.map_or(Ok(()), |phone| daemon.pushes.renew(&phone, None)),
            )
        }
        Request::RegisterPushToken(request) => {
            outbox.on_phone(Some(request.token.clone()));
            let preferences = request.preferences.map(serde_json::to_value).transpose();
            let renew = |chosen: Option<_>| daemon.pushes.renew(&request.token, chosen.as_ref());
            noted_phone(text, preferences.map_err(Into::into).and_then(renew))
        }
        Request::PushUnregisterRequest(request) => {
            if let Err(error) = daemon.pushes.forget(&request.token) {
                return Ok(not_done(text, &error.to_string()).into());
            }
            let phone = outbox.phone();
            if phone.is_some_and(|phone| phone.trim() == request.token.trim()) {
                outbox.on_phone(None);
            }
            let request_id = request.request_id;
            SessionOutboundMessage::PushUnregisterResponse(Box::new(PushUnregisterResponse {
                r#type: Default::default(),
                payload: PushUnregisterResponsePayload { request_id },
            }))
            .into()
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
            let more = daemon.more_addresses.look().await;
            match server_info::details(daemon, request.request_id, providers, more) {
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
            let id = request.request_id;
            let given = request.reason.filter(|reason| !reason.trim().is_empty());
            let reason = given.as_deref().unwrap_or("client_restart_rpc").trim();
            let reason = reason.to_owned();
            let given = given.map(|reason| ("reason", reason));
            let heard = noted("restart_requested", id.clone(), given, outbox);
            outbox.frame(heard).await;
            let terminals = match request.kill_terminals {
                Some(true) => TerminalFate::End,
                _ => TerminalFate::Stay,
            };
            let about = Intent {
                what: "restart",
                id,
                reason,
                terminals,
            };
            Notice::Restart {
                reason: about.reason.clone(),
                terminals,
            }
            .send();
            about.write(daemon, outbox);
            Reply::Nothing
        }
        Request::ShutdownServerRequest(request) => {
            let id = request.request_id;
            let heard = noted("shutdown_requested", id.clone(), None, outbox);
            outbox.frame(heard).await;
            let terminals = match request.keep_terminals {
                Some(true) => TerminalFate::Stay,
                _ => TerminalFate::End,
            };
            let reason = "client_shutdown_rpc".to_owned();
            let about = Intent {
                what: "shutdown",
                id,
                reason,
                terminals,
            };
            Notice::Stop {
                reason: about.reason.clone(),
                terminals,
            }
            .send();
            about.write(daemon, outbox);
            Reply::Nothing
        }
        other => return Err(other),
    })
}

fn done(text: &str, answer: Result<SessionOutboundMessage, NotDone>) -> Reply {
    let frame = answer.map(session);
    frame
        .unwrap_or_else(|error| not_done(text, &error.to_string()))
        .into()
}

/// Nothing to say if a phone was noted.
fn noted_phone(text: &str, noted: anyhow::Result<()>) -> Reply {
    match noted {
        Ok(()) => Reply::Nothing,
        Err(error) => not_done(text, &error.to_string()).into(),
    }
}

/// What a client asked the supervisor for.
struct Intent {
    what: &'static str,
    id: String,
    reason: String,
    terminals: TerminalFate,
}

impl Intent {
    /// Writes to the log itself, because the supervisor may be busy.
    fn write(&self, daemon: &Daemon, outbox: &Outbox) {
        let line = json!({
            "level": "warn",
            "time": format!("{:.3}", jiff::Timestamp::now()),
            "pid": std::process::id(),
            "name": "DaemonWorker",
            "msg": "Lifecycle intent dispatched",
            "type": self.what,
            "clientId": outbox.session.client,
            "requestId": self.id,
            "reason": self.reason,
            "keepTerminals": self.terminals.stay(),
        });
        let place = LogPlace::usual(&daemon.home);
        LogFile::new(place).write(format!("{line}\n").as_bytes());
    }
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
