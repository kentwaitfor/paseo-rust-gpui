//! What clients see of the daemon's settings.

use paseo_protocol::{
    GetDaemonConfigRequestMessage, GetDaemonConfigResponseMessage,
    GetDaemonConfigResponseMessagePayload, MutableDaemonConfig, SessionOutboundMessage,
    UsageListReportsRequestMessage, UsageListReportsResponseMessage,
    UsageListReportsResponseMessagePayload,
};
use serde_json::json;

use super::Daemon;
use crate::config::ForClients;

/// There are no meters of what the user's plans have left. The makers of the providers document
/// no way for another program to read that.
pub const NO_USAGE: &str = "Usage is off on this host.";

/// The settings as clients read them. What this daemon does not do is off, whatever the user
/// chose, so that no client offers it.
pub fn for_clients(
    chosen: ForClients,
    origins: &[String],
) -> serde_json::Result<MutableDaemonConfig> {
    let mut settings = json!({
        "relay": { "enabled": false, "requireProtectedSecurity": true },
        "tools": { "enabled": false, "groups": {
            "orchestration": false, "schedules": false, "changeRequests": false, "browser": false,
        } },
        "mcp": { "enabled": false, "injectIntoAgents": false },
        "browserTools": { "enabled": false },
        "usage": { "enabled": false },
        "cors": { "allowedOrigins": origins },
        "app": { "baseUrl": chosen.app },
        "providers": chosen.providers,
        "metadataGeneration": { "providers": [] },
        "autoArchiveAfterMerge": false,
        "enableTerminalAgentHooks": false,
        "idleRuntimeCleanup": false,
        "resumeOnStartup": chosen.resume_on_startup,
        "resumePrompt": chosen.resume_prompt,
        "appendSystemPrompt": chosen.instructions,
        "pluginsEnabled": false,
        "plugins": {},
        "skills": {},
    });
    if let Some(profiles) = chosen.agent_profiles {
        settings["agentProfiles"] = profiles;
    }
    serde_json::from_value(settings)
}

pub fn get(daemon: &Daemon, request: GetDaemonConfigRequestMessage) -> SessionOutboundMessage {
    SessionOutboundMessage::GetDaemonConfigResponse(Box::new(GetDaemonConfigResponseMessage {
        r#type: Default::default(),
        payload: GetDaemonConfigResponseMessagePayload {
            request_id: request.request_id,
            config: daemon.settings.clone(),
            extra: Default::default(),
        },
    }))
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
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn clients_see_the_users_providers_and_nothing_that_is_missing() {
        let providers = json!({ "claude": { "enabled": false, "order": 3 } });
        let chosen = ForClients {
            app: "https://app.example".into(),
            providers: providers.as_object().cloned().unwrap(),
            resume_on_startup: true,
            instructions: "Be brief.".into(),
            ..ForClients::default()
        };
        let seen = for_clients(chosen, &["https://a.example".into()]).unwrap();
        let seen: Value = serde_json::to_value(seen).unwrap();
        assert_eq!(seen["providers"], providers);
        assert_eq!(seen["cors"]["allowedOrigins"], json!(["https://a.example"]));
        assert_eq!(seen["usage"]["enabled"], false);
        assert_eq!(seen["resumeOnStartup"], true);
        assert_eq!(seen["appendSystemPrompt"], "Be brief.");
        assert_eq!(seen["pluginsEnabled"], false);
    }
}
