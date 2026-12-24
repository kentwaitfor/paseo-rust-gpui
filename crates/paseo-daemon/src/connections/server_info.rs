//! What the daemon says about itself, first thing after a client is let in.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use paseo_protocol::{
    DaemonFrame, SessionOutboundMessage, StatusMessage, StatusMessagePayload, WSSessionOutbound,
};
use serde_json::{Map, Value, json};

use super::Daemon;

/// The version of Paseo whose behavior this daemon copies. Clients decide by it what to offer.
pub const PASEO_VERSION: &str = "0.22.4";

/// The abilities Paseo 0.22.4 lists. The daemon does not have all of them yet, and answers a
/// request it does not know with an error. The list must be right before anyone uses it daily.
const FEATURES: &str = include_str!("features.json");

const OWNER_PERMISSIONS: [&str; 9] = [
    "daemon.read",
    "daemon.manage",
    "tunnel.manage",
    "access.manage",
    "workspace.read",
    "workspace.write",
    "workspace.manage",
    "automation.manage",
    "hub.execute",
];

#[derive(Debug)]
pub struct ServerIdentity {
    pub server_id: String,
    pub host_name: String,
    pub machine_kind: Option<&'static str>,
}

pub fn message(daemon: &Daemon) -> DaemonFrame {
    let mut info = json!({
        "protocolVersion": paseo_core::access::PROTOCOL_VERSION,
        "serverId": daemon.identity.server_id,
        "hostname": daemon.identity.host_name,
        "version": PASEO_VERSION,
        "sourceId": "owner",
        "permissions": OWNER_PERMISSIONS,
        "desktopManaged": false,
        "passwordConfigured": daemon.passwords.is_set(),
        "passwordManagedByEnv": daemon.passwords.set_by_environment(),
        "localCredentialAuth": false,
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
        "features": features(),
    });
    let mut extra: Map<String, Value> =
        std::mem::take(info.as_object_mut().unwrap_or(&mut Map::new()));
    if let Some(kind) = daemon.identity.machine_kind {
        extra.insert("machineKind".into(), kind.into());
    }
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

fn features() -> Value {
    // The file is part of the program, and a test reads it.
    serde_json::from_str(FEATURES).unwrap_or_default()
}

pub async fn health(State(_): State<Arc<Daemon>>) -> Json<Value> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    Json(json!({ "status": "ok", "timestamp": now.as_secs() }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_feature_list_can_be_read() {
        assert_eq!(
            super::features().as_object().map(serde_json::Map::len),
            Some(151)
        );
    }
}
