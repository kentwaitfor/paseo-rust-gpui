//! What an agent works with, on one line.

use paseo_protocol::{AgentSnapshotPayload, ProviderSnapshotEntry};

use super::models::{Chosen, Runs, all, label_of};
use super::{mode_label, thinking_label};
use crate::context::Context;

/// Its model, how much it thinks, its mode and how full its context is, such as
/// "Fast · High · Plan · 12k / 200k tokens (6%)". `None` until it has a model.
///
/// As long as its provider is not among the known ones, the model goes by its ID.
pub fn facts(agent: &AgentSnapshotPayload, providers: &[ProviderSnapshotEntry]) -> Option<String> {
    let runs = Runs::of(agent);
    let has_model = [runs.model, runs.chosen_model]
        .into_iter()
        .flatten()
        .any(|id| !id.trim().is_empty());
    if !has_model {
        return None;
    }
    let provider = providers
        .iter()
        .find(|entry| entry.provider == agent.provider);
    let models = provider.map(all).unwrap_or_default();
    let chosen = Chosen::among(&models, runs);
    let model = chosen.model.as_deref().map(|id| label_of(&models, id));
    let level = chosen.level_name().map(Into::into);
    let level = level.or_else(|| Some(thinking_label(chosen.level.as_deref()?, None)));
    let modes = &agent.available_modes;
    let is_current = |id: &str| agent.current_mode_id.as_deref() == Some(id);
    let mode = modes.iter().find(|mode| is_current(&mode.id));
    let mode = mode.or(modes.first());
    let mode = mode.map(|mode| mode_label(&mode.id, Some(&mode.label)));
    let context = Context::of(agent.last_usage.as_ref());
    let context = context.tokens().zip(context.percentage());
    let context = context.map(|(tokens, part)| format!("{tokens} ({}%)", part.min(100.).round()));
    let facts = [model, level, mode, context];
    Some(facts.into_iter().flatten().collect::<Vec<_>>().join(" · "))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn agent(more: &Value) -> AgentSnapshotPayload {
        let mut said = json!({
            "id": "a", "provider": "own", "cwd": "/", "model": null, "status": "idle",
            "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z",
            "lastUserMessageAt": null, "title": null, "labels": {}, "availableModes": [],
            "capabilities": {
                "supportsStreaming": true, "supportsSessionPersistence": true,
                "supportsDynamicModes": true, "supportsMcpServers": true,
                "supportsReasoningStream": true, "supportsToolInvocations": true,
            },
            "currentModeId": null, "persistence": null, "pendingPermissions": [],
        });
        let more = more.as_object().unwrap().clone();
        said.as_object_mut().unwrap().extend(more);
        serde_json::from_value(said).unwrap()
    }

    #[test]
    fn the_line_says_what_is_known() {
        let provider = json!({
            "provider": "own", "status": "ready", "enabled": true,
            "models": [{
                "provider": "own", "id": "fast", "label": "Fast One", "isSelectable": false,
                "thinkingOptions": [{ "id": "xhigh", "label": "XHigh" }],
            }],
        });
        let providers = [serde_json::from_value(provider).unwrap()];
        assert_eq!(facts(&agent(&json!({})), &providers), None);
        let mut said = json!({ "model": "fast" });
        assert_eq!(facts(&agent(&said), &[]).unwrap(), "fast");
        assert_eq!(
            facts(&agent(&said), &providers).unwrap(),
            "Fast One · Extra high"
        );
        said["thinkingOptionId"] = "very_high".into();
        said["currentModeId"] = "gone".into();
        said["availableModes"] = json!([{ "id": "plan", "label": "Plan It" }]);
        said["lastUsage"] =
            json!({ "contextWindowUsedTokens": 300_000, "contextWindowMaxTokens": 200_000 });
        assert_eq!(
            facts(&agent(&said), &[]).unwrap(),
            "fast · Very high · Plan it · 300k / 200k tokens (100%)"
        );
    }
}
