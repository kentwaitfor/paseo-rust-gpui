//! What the tests of several modules need.

use paseo_client::directory::{Agent, Placement, Turn};
use serde_json::{Value, json};

/// An agent that rests, with whatever else is given.
pub(crate) fn agent(id: &str, workspace: &str, minute: u32, more: &Value) -> Agent {
    let time = format!("2026-01-01T00:{minute:02}:00.000Z");
    let mut said = json!({
        "id": id, "provider": "mock", "cwd": "/", "workspaceId": workspace, "model": null,
        "createdAt": time, "updatedAt": time, "lastUserMessageAt": null, "status": "idle",
        "capabilities": {
            "supportsStreaming": true, "supportsSessionPersistence": true,
            "supportsDynamicModes": true, "supportsMcpServers": true,
            "supportsReasoningStream": true, "supportsToolInvocations": true,
        },
        "currentModeId": null, "availableModes": [], "pendingPermissions": [],
        "persistence": null, "title": null, "labels": {},
    });
    let more = more.as_object().unwrap().clone();
    said.as_object_mut().unwrap().extend(more);
    Agent {
        said: serde_json::from_value(said).unwrap(),
        placement: Placement::Unsaid,
        turn: Turn::default(),
        stopping: None,
    }
}
