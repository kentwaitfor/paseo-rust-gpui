//! What clients see of the daemon's settings.

use std::sync::Arc;

use paseo_protocol::{
    DaemonConfigReloadRequest, DaemonConfigReloadResponse, DaemonConfigReloadResponsePayload,
    DaemonFrame, GetDaemonConfigRequestMessage, GetDaemonConfigResponseMessage,
    GetDaemonConfigResponseMessagePayload, MutableDaemonConfig, SessionOutboundMessage,
    SetDaemonConfigRequestMessage, SetDaemonConfigResponseMessage,
    SetDaemonConfigResponseMessagePayload, UsageListReportsRequestMessage,
    UsageListReportsResponseMessage, UsageListReportsResponseMessagePayload,
};
use serde_json::{Value, json};

use super::server_info::status;
use super::{Daemon, Relay};
use crate::adapters::git;
use crate::agent_tools::Switches;
use crate::config::{LISTEN, PASSWORD, Settings};
use crate::updates::Update;

/// There are no meters of what the user's plans have left. The makers of the providers document
/// no way for another program to read that.
pub const NO_USAGE: &str = "Usage is off on this host.";

/// The settings as clients read them. What this daemon does not do is off, whatever the user
/// chose, so that no client offers it.
pub fn shown(settings: &Settings) -> serde_json::Result<MutableDaemonConfig> {
    let mut shown = settings.chosen();
    let tools = Switches::read(&shown);
    let fixed = json!({
        "tools": { "enabled": tools.are_on, "groups": {
            "orchestration": tools.of_agents,
            "changeRequests": tools.watches,
            "schedules": tools.schedules,
            "browser": false,
        } },
        "mcp": { "enabled": tools.are_served, "injectIntoAgents": tools.are_on },
        "browserTools": { "enabled": false },
        "usage": { "enabled": false },
        "pluginsEnabled": false,
        "plugins": {},
    });
    shown.extend(fixed.as_object().cloned().unwrap_or_default());
    // Older clients read a profile's options from another field.
    let profiles = shown.get_mut("agentProfiles").and_then(Value::as_array_mut);
    for profile in profiles.into_iter().flatten() {
        if let Some(options) = profile.get("options").cloned() {
            profile["featureValues"] = options;
        }
    }
    serde_json::from_value(shown.into())
}

pub fn get(
    daemon: &Daemon,
    request: GetDaemonConfigRequestMessage,
) -> Result<SessionOutboundMessage, String> {
    let payload = GetDaemonConfigResponseMessagePayload {
        request_id: request.request_id,
        config: shown(&daemon.settings).map_err(|error| error.to_string())?,
        extra: Default::default(),
    };
    Ok(SessionOutboundMessage::GetDaemonConfigResponse(Box::new(
        GetDaemonConfigResponseMessage {
            r#type: Default::default(),
            payload,
        },
    )))
}

pub async fn change(
    daemon: &Arc<Daemon>,
    request: SetDaemonConfigRequestMessage,
) -> Result<SessionOutboundMessage, String> {
    let patch = serde_json::to_value(request.config).map_err(|error| error.to_string())?;
    let patch = patch.as_object().cloned().unwrap_or_default();
    let changed = daemon.settings.change(patch).await;
    if changed.map_err(|error| error.to_string())? {
        let followed = follow(daemon).await;
        followed.map_err(|error| format!("{error:#}"))?;
    }
    let payload = SetDaemonConfigResponseMessagePayload {
        request_id: request.request_id,
        config: shown(&daemon.settings).map_err(|error| error.to_string())?,
        extra: Default::default(),
    };
    Ok(SessionOutboundMessage::SetDaemonConfigResponse(Box::new(
        SetDaemonConfigResponseMessage {
            r#type: Default::default(),
            payload,
        },
    )))
}

/// Reads the user's file again.
pub async fn reload(
    daemon: &Arc<Daemon>,
    request: DaemonConfigReloadRequest,
) -> Result<SessionOutboundMessage, String> {
    // The file must not get another password between the reading and the change.
    let password = daemon.passwords.hold().await;
    let reloaded = daemon.settings.reload().await;
    let mut reloaded = reloaded.map_err(|error| error.to_string())?;
    let more = std::mem::take(&mut reloaded.more);
    if daemon.more_addresses.follow(daemon, more).await {
        reloaded.applied.push(LISTEN.into());
    }
    if let Some(is_set) = password.follow(daemon.settings.saved_password()) {
        if is_set {
            daemon.sessions.cut_off(None);
        }
        daemon.updates.publish(Update::Password);
        reloaded.applied.push(PASSWORD.into());
    }
    reloaded.applied.sort();
    if reloaded.is_different {
        git::limit(daemon.settings.git());
        let followed = follow(daemon).await;
        followed.map_err(|error| format!("{error:#}"))?;
    }
    let payload = DaemonConfigReloadResponsePayload {
        request_id: request.request_id,
        applied_paths: reloaded.applied,
        restart_required_paths: reloaded.need_restart,
        override_controlled_paths: reloaded.fixed,
        extra: Default::default(),
    };
    Ok(SessionOutboundMessage::DaemonConfigReloadResponse(
        Box::new(DaemonConfigReloadResponse {
            r#type: Default::default(),
            payload,
        }),
    ))
}

/// Does what the new settings ask for, and tells the clients.
async fn follow(daemon: &Arc<Daemon>) -> anyhow::Result<()> {
    let wants = || daemon.settings.wants_agent_hooks();
    daemon.agent_hooks.follow(wants).await;
    let make = || (daemon.providers)(&daemon.settings);
    daemon.agents.replace_providers(make).await?;
    Relay::follow(daemon)?;
    daemon.updates.publish(Update::Settings);
    Ok(())
}

/// Tells a client that the settings changed.
pub fn changed(settings: &Settings, subscription: Option<String>) -> Option<DaemonFrame> {
    let shown = shown(settings).and_then(serde_json::to_value);
    let shown = shown.inspect_err(|error| tracing::error!(%error, "cannot tell the settings"));
    let id = subscription.map(|id| ("subscriptionId".into(), id.into()));
    let fields = [("config".into(), shown.ok()?)].into_iter().chain(id);
    Some(status("daemon_config_changed", fields.collect()))
}

pub fn usage(request: UsageListReportsRequestMessage) -> SessionOutboundMessage {
    SessionOutboundMessage::UsageListReportsResponse(Box::new(UsageListReportsResponseMessage {
        r#type: Default::default(),
        payload: UsageListReportsResponseMessagePayload {
            request_id: request.request_id,
            error: Some(NO_USAGE.into()),
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_see_the_switches_that_the_daemon_follows() {
        let seen = |daemon: Value| {
            let settings = Settings::new("".into(), &json!({ "daemon": daemon }), String::new());
            let seen = serde_json::to_value(shown(&settings).unwrap()).unwrap();
            let paths = [
                "/tools/enabled",
                "/tools/groups/orchestration",
                "/tools/groups/schedules",
                "/mcp/enabled",
                "/mcp/injectIntoAgents",
                "/enableTerminalAgentHooks",
            ];
            paths.map(|path| seen.pointer(path).and_then(Value::as_bool).unwrap())
        };
        assert_eq!(seen(json!({})), [true, true, true, true, true, false]);
        let older = json!({ "mcp": { "enabled": false } });
        assert_eq!(seen(older), [false, true, true, false, false, false]);
        let chosen = json!({
            "tools": { "enabled": false, "groups": { "orchestration": false, "schedules": false } },
            "enableTerminalAgentHooks": true,
        });
        assert_eq!(seen(chosen), [false, false, false, true, false, true]);
    }

    #[test]
    fn clients_see_what_the_user_chose_and_nothing_that_is_missing() {
        let providers = json!({ "claude": { "enabled": false, "order": 3 } });
        let profile = json!({
            "id": "p", "name": "P", "provider": "codex", "options": { "plan_mode": true },
        });
        let saved = json!({
            "daemon": {
                "usage": { "enabled": true },
                "autoArchiveAfterMerge": true,
                "appendSystemPrompt": "Be brief.",
                "agentProfiles": [profile],
            },
            "agents": { "providers": providers, "resumeOnStartup": true },
        });
        let settings = Settings::new("".into(), &saved, "https://app.example".into());
        let seen = serde_json::to_value(shown(&settings).unwrap()).unwrap();
        assert_eq!(seen["providers"], providers);
        assert_eq!(seen["app"]["baseUrl"], "https://app.example");
        assert_eq!(seen["usage"]["enabled"], false);
        assert_eq!(seen["autoArchiveAfterMerge"], true);
        assert_eq!(seen["resumeOnStartup"], true);
        assert_eq!(seen["appendSystemPrompt"], "Be brief.");
        assert_eq!(seen["pluginsEnabled"], false);
        assert_eq!(
            seen["agentProfiles"][0]["featureValues"],
            json!({ "plan_mode": true })
        );
    }
}
