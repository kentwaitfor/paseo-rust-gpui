//! Shows what the lock file says about a daemon, and what the daemon says itself.

use std::path::Path;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::Outcome;
use super::client::{Client, REPLACED, TOO_LATE};
use super::failure::Failure;
use crate::adapters::lock_file::Instance;
use crate::config::Summary;

const LIMIT: Duration = Duration::from_millis(1500);
const CONNECTED: &str = "connectedDaemon";

/// What the daemon's answer has, and its name here.
const LIVE: [(&str, &str); 9] = [
    ("daemonVersion", "version"),
    ("workerPid", "pid"),
    ("daemonNode", "nodePath"),
    ("providers", "providers"),
    ("relay", "relay"),
    ("tailscale", "tailscale"),
    ("extraListeners", "extraListeners"),
    ("terminals", "terminalsUnavailable"),
    ("terminalCleanupUnconfirmed", "terminalCleanupUnconfirmed"),
];

pub async fn status(home: &Path) -> Result<Outcome, Failure> {
    let daemon = Instance::running(home)?;
    let mut data = local(home, daemon.as_ref())?;
    match daemon.filter(|daemon| daemon.listen.is_some()) {
        Some(daemon) => live(home, &daemon, &mut data).await?,
        None => {
            data.insert(CONNECTED.into(), json!("not_probed"));
        }
    }
    let lines = data.iter().map(|(name, value)| match value {
        Value::String(text) => format!("{name}: {text}"),
        value => format!("{name}: {value}"),
    });
    Ok(Outcome {
        text: lines.collect::<Vec<_>>().join("\n"),
        id: "daemon".into(),
        data,
    })
}

fn local(home: &Path, daemon: Option<&Instance>) -> Result<Map<String, Value>, Failure> {
    let settings = Summary::read(home)?;
    let listen = daemon.and_then(|daemon| daemon.listen.as_ref());
    let state = match (daemon, listen) {
        (None, _) => "stopped",
        (Some(_), None) => "not_ready",
        (Some(_), Some(_)) => "running",
    };
    let mut data = Map::from_iter([
        ("home".into(), json!(home)),
        ("pid".into(), json!(daemon.map(Instance::pid))),
        ("startedAt".into(), json!(daemon.map(Instance::started_at))),
        ("listen".into(), json!(listen)),
    ]);
    // Left out if there is none.
    let known = [
        (
            "ownerEndpoint",
            daemon.and_then(|it| it.owner_endpoint.as_ref()),
        ),
        ("serverId", daemon.and_then(|it| it.server_id.as_ref())),
    ];
    for (name, value) in known {
        if let Some(value) = value {
            data.insert(name.into(), json!(value));
        }
    }
    let host = daemon.and_then(|daemon| daemon.hostname.as_ref());
    let desktop = daemon.is_some_and(|daemon| daemon.desktop_managed);
    data.extend([
        ("hostname".into(), json!(host)),
        ("configuredListen".into(), json!(settings.listen)),
        ("localDaemon".into(), json!(state)),
        ("desktopManaged".into(), json!(desktop)),
        ("logPath".into(), json!(settings.log)),
    ]);
    Ok(data)
}

/// Adds what the daemon says. A daemon that does not answer is no failure.
async fn live(
    home: &Path,
    daemon: &Instance,
    data: &mut Map<String, Value>,
) -> Result<(), Failure> {
    let mut client = match Client::connect(home, daemon, LIMIT).await {
        Ok(client) => client,
        Err(failure) => {
            let state = match &*failure.code {
                "AUTH_REQUIRED" => "auth_required",
                "AUTH_FAILED" => "auth_failed",
                _ => "unreachable",
            };
            data.insert(CONNECTED.into(), json!(state));
            data.insert("note".into(), json!(failure.message));
            return Ok(());
        }
    };
    let status = client.status(LIMIT).await;
    // It must be the daemon that the lock file told of.
    if !Instance::running(home)?.is_some_and(|now| now.is_same(daemon)) {
        let message = "Supervisor exited or was replaced during status observation.";
        return Err(Failure::new(REPLACED, message));
    }
    for (name, own) in [("serverId", "/serverId"), ("daemonVersion", "/version")] {
        let value = client.says(own);
        if !value.is_null() {
            data.insert(name.into(), value.clone());
        }
    }
    let is_open = client.is_open();
    client.close().await;
    let state = if is_open { "reachable" } else { "unreachable" };
    match status {
        Ok(status) => {
            for (name, own) in LIVE {
                if let Some(value) = status.get(own) {
                    data.insert(name.into(), value.clone());
                }
            }
            data.insert(CONNECTED.into(), json!(state));
        }
        Err(failure) => {
            data.insert(CONNECTED.into(), json!(state));
            let (code, why) = (failure.code, failure.message);
            let note = format!("Status details unavailable ({code}): {why}");
            if !is_open || code != TOO_LATE {
                return Err(Failure::new(code, note).with_details(data.clone()));
            }
            data.insert("note".into(), json!(note));
        }
    }
    Ok(())
}
