//! Scripts and services in the form that clients read.

use paseo_core::scripts::Shown;
use paseo_protocol::{
    WorkspaceScriptHealth, WorkspaceScriptLifecycle, WorkspaceScriptPayload,
    WorkspaceScriptPayloadType,
};

pub fn scripts(scripts: Vec<Shown>) -> Vec<WorkspaceScriptPayload> {
    scripts.into_iter().map(script).collect()
}

fn script(script: Shown) -> WorkspaceScriptPayload {
    WorkspaceScriptPayload {
        hostname: script.name.clone(),
        script_name: script.name,
        r#type: Some(match script.is_service {
            true => WorkspaceScriptPayloadType::Service,
            false => WorkspaceScriptPayloadType::Script,
        }),
        port: script.port.map(|port| port.0),
        // There are no tunnels yet, which would also fill the addresses.
        local_proxy_url: Some(None),
        public_proxy_url: Some(None),
        proxy_url: Some(None),
        tunnel: Some(None),
        lifecycle: match script.is_running {
            true => WorkspaceScriptLifecycle::Running,
            false => WorkspaceScriptLifecycle::Stopped,
        },
        health: script.is_healthy.map(|is_healthy| match is_healthy {
            true => WorkspaceScriptHealth::Healthy,
            false => WorkspaceScriptHealth::Unhealthy,
        }),
        exit_code: Some(script.code.map(|code| (code as f64).into())),
        terminal_id: Some(script.terminal),
    }
}
