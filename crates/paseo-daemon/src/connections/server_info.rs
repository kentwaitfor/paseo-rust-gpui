//! What the daemon says about itself, first thing after a client is let in.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use paseo_protocol::{
    DaemonFrame, DaemonGetStatusResponse, DaemonGetStatusResponsePayload,
    DaemonGetStatusResponsePayloadExtraListenersItem as Item,
    DaemonGetStatusResponsePayloadExtraListenersItemState as ItemState,
    DaemonGetStatusResponsePayloadProvidersItem,
    DaemonGetStatusResponsePayloadTerminalCleanupUnconfirmedItem, PingMessage, PongMessage,
    PongMessagePayload, SessionOutboundMessage, StatusMessage, StatusMessagePayload,
    WSSessionOutbound,
};
use serde_json::{Map, Value, json};

use crate::installations::Presence;
use crate::terminal_worker::{ReapError, unconfirmed};

use super::Daemon;
use super::more_addresses::State as Known;
use super::sessions::Session;

/// The version of Paseo whose behavior this daemon copies. Clients decide by it what to offer.
pub const PASEO_VERSION: &str = "0.22.4";

/// The abilities Paseo 0.22.4 lists.
const FEATURES: &str = include_str!("features.json");

/// Those that this daemon does not have yet, so that clients do not offer them. Whoever adds one
/// takes its line out.
const MISSING: [&str; 35] = [
    "connectedHosts",
    "daemonSelfUpdate",
    "fxProvider",
    "gooseProvider",
    "hermesProvider",
    "hopliteProvider",
    "hostMultiplexing",
    "hubAgentRpc",
    "hubRelationship",
    "mcpServer",
    "mcpServerOAuth",
    "networkTunnel",
    "pluginGitManagement",
    "pluginLogs",
    "pluginManagement",
    "pluginNotifications",
    "pluginRegistry",
    "pluginRegistryScorecards",
    "pluginRequired",
    "pluginSettings",
    "pluginSourceInstallation",
    "pluginSourceUpdates",
    "pluginSubscriptions",
    "pluginThemes",
    "pluginTimelineItems",
    "plugins",
    "providerUsageList",
    "routedNetworkTunnel",
    "speechSettings",
    "tailscale",
    "tunnelProviders",
    "usageReportUpdates",
    "usageSetting",
    "usageSources",
    "workspaceScriptTunnels",
];

#[derive(Debug)]
pub struct ServerIdentity {
    pub server_id: String,
    pub host_name: String,
    pub machine_kind: Option<&'static str>,
    /// Paseo's desktop app started the daemon.
    pub desktop: bool,
    pub started_at: String,
}

pub fn message(daemon: &Daemon, session: &Session, subscription: Option<String>) -> DaemonFrame {
    let mut info = json!({
        "protocolVersion": paseo_core::access::PROTOCOL_VERSION,
        "serverId": daemon.identity.server_id,
        "hostname": daemon.identity.host_name,
        "version": PASEO_VERSION,
        "sourceId": "owner",
        "permissions": session.rights().list(),
        "desktopManaged": daemon.identity.desktop,
        "passwordConfigured": daemon.passwords.is_set(),
        "passwordManagedByEnv": daemon.passwords.set_by_environment(),
        "localCredentialAuth": session.is_local(),
        "capabilities": { "voice": {
            "dictation": {
                "enabled": false,
                "reason": "Dictation is off. Turn it on in Settings > Voice.",
            },
            "voice": {
                "enabled": false,
                "reason": "Voice mode is off. Turn it on in Settings > Voice.",
            },
        } },
        "features": features(daemon.identity.desktop),
    });
    let mut extra: Map<String, Value> =
        std::mem::take(info.as_object_mut().unwrap_or(&mut Map::new()));
    if let Some(kind) = daemon.identity.machine_kind {
        extra.insert("machineKind".into(), kind.into());
    }
    extra.extend(subscription.map(|id| ("subscriptionId".into(), id.into())));
    status("server_info", extra)
}

pub fn status(status: &str, extra: Map<String, Value>) -> DaemonFrame {
    session(SessionOutboundMessage::Status(Box::new(StatusMessage {
        r#type: Default::default(),
        payload: StatusMessagePayload {
            status: status.into(),
            extra,
        },
    })))
}

pub fn session(message: SessionOutboundMessage) -> DaemonFrame {
    DaemonFrame::Session(Box::new(WSSessionOutbound {
        r#type: Default::default(),
        message,
    }))
}

/// What this daemon offers. The `desktop` app updates the daemon that it started, so that one does not
/// offer to update itself.
fn features(desktop: bool) -> Value {
    // The file is part of the program, and a test reads it.
    let mut features: Value = serde_json::from_str(FEATURES).unwrap_or_default();
    let of_desktop = desktop.then_some("daemonSelfUpdate");
    if let Some(features) = features.as_object_mut() {
        for name in MISSING.into_iter().chain(of_desktop) {
            features.insert(name.into(), false.into());
        }
    }
    features
}

/// Lets the client measure how long a message takes.
pub fn pong(ping: PingMessage) -> SessionOutboundMessage {
    let now = jiff::Timestamp::now().as_millisecond();
    let payload = PongMessagePayload {
        request_id: ping.request_id,
        client_sent_at: ping.client_sent_at,
        server_received_at: now,
        server_sent_at: now,
    };
    SessionOutboundMessage::Pong(Box::new(PongMessage {
        r#type: Default::default(),
        payload,
    }))
}

/// The short form for programs that do not open a connection.
pub async fn http_status(State(daemon): State<Arc<Daemon>>) -> Json<Value> {
    let mut info = json!({
        "status": "server_info",
        "serverId": daemon.identity.server_id,
        "hostname": daemon.identity.host_name,
        "version": PASEO_VERSION,
        "listen": daemon.listen,
        "passwordConfigured": daemon.passwords.is_set(),
        "passwordManagedByEnv": daemon.passwords.set_by_environment(),
    });
    if let Some(kind) = daemon.identity.machine_kind {
        info["machineKind"] = kind.into();
    }
    Json(info)
}

/// What `paseo daemon status` shows.
/// `providers` are those that it tells of, and `more` the addresses besides the main one.
/// It fails if nobody can say whether all terminals that had to end are gone.
pub fn details(
    daemon: &Daemon,
    request_id: String,
    providers: Vec<Presence>,
    more: Vec<(String, Known)>,
) -> Result<DaemonGetStatusResponse, ReapError> {
    let left = unconfirmed(&daemon.home)?.into_iter().map(|one| {
        DaemonGetStatusResponsePayloadTerminalCleanupUnconfirmedItem {
            pid: f64::from(i32::from(one.pid)).into(),
            role: one.role.as_str().into(),
            reason: one.reason.as_str().into(),
            detail: one.detail,
        }
    });
    let program = std::env::current_exe().unwrap_or_default();
    let providers = providers.into_iter().map(|found| {
        let error = found.is_there.as_ref().err().cloned();
        DaemonGetStatusResponsePayloadProvidersItem {
            provider: found.provider,
            available: found.is_there == Ok(true),
            error: Some(error),
        }
    });
    let more = more.into_iter().map(|(address, state)| Item {
        address,
        state: match state {
            Known::Listening => ItemState::Listening,
            Known::Trying | Known::Waiting => ItemState::Waiting,
        },
    });
    Ok(DaemonGetStatusResponse {
        r#type: Default::default(),
        payload: DaemonGetStatusResponsePayload {
            request_id,
            server_id: daemon.identity.server_id.clone(),
            version: Some(Some(PASEO_VERSION.into())),
            pid: f64::from(std::process::id()).into(),
            node_path: program.to_string_lossy().into_owned(),
            started_at: Some(Some(daemon.identity.started_at.clone())),
            listen: Some(daemon.listen.clone()),
            tailscale: None,
            extra_listeners: Some(more.collect()),
            relay: Some(Some(daemon.relay.status())),
            providers: providers.collect(),
            terminal_cleanup_unconfirmed: Some(left.collect()),
            terminals_unavailable: daemon.terminals.newer().map(ToString::to_string),
            password_configured: Some(daemon.passwords.is_set()),
            password_managed_by_env: Some(daemon.passwords.set_by_environment()),
            extra: Map::new(),
        },
    })
}

pub async fn health(State(_): State<Arc<Daemon>>) -> Json<Value> {
    let now = format!("{:.3}", jiff::Timestamp::now());
    Json(json!({ "status": "ok", "timestamp": now }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_that_of_paseo_and_says_what_is_missing() {
        let paseo: Map<String, Value> = serde_json::from_str(FEATURES).unwrap();
        assert_eq!(paseo.len(), 151);
        for desktop in [false, true] {
            let own = features(desktop);
            let own = own.as_object().unwrap();
            assert!(own.keys().eq(paseo.keys()));
            let off = own.values().filter(|value| **value == false).count();
            assert_eq!(off, MISSING.len());
            assert_eq!(own["daemonSelfUpdate"], false);
            assert_eq!(own["agentMessageQueue"], true);
        }
    }
}
