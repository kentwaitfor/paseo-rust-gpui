//! All that there is to choose for one agent.

use paseo_client::directory::Choice;
use paseo_protocol::{AgentSnapshotPayload, ProviderSnapshotEntry, ProviderSnapshotEntryStatus};

use crate::models::Offer;

use super::{Chosen, Parts, Runs, Shape, mode_label, model_name, next, options};

/// A way for an agent to work, such as asking before it changes anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub sign: ModeSign,
}

/// The icon of a mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeSign {
    Robot,
    Shield,
    Alert,
    Check,
    Dots,
    Off,
    Plus,
    Question,
}

impl ModeSign {
    /// `mode` is what the provider says of it, if it lists it.
    fn of(mode: Option<&paseo_protocol::AgentMode>) -> Self {
        let Some(mode) = mode else { return Self::Robot };
        match mode.icon.as_deref() {
            Some("Shield") => Self::Shield,
            Some("ShieldAlert") => Self::Alert,
            Some("ShieldCheck") | None => Self::Check,
            Some("ShieldEllipsis") => Self::Dots,
            Some("ShieldOff") => Self::Off,
            Some("ShieldPlus") => Self::Plus,
            Some("ShieldQuestionMark") => Self::Question,
            Some(_) => Self::Robot,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Controls {
    /// The name of the model.
    pub model: String,
    /// The model by the name that the agent has for it.
    pub runs: Option<String>,
    /// All that it could have instead.
    pub models: Offer,
    /// It, and how much it thinks.
    pub chosen: Chosen,
    pub modes: Vec<Mode>,
    /// The mode that the agent says it is in.
    pub mode: Option<String>,
    pub options: Vec<Shape>,
}

impl Controls {
    /// `providers` are those that are known for the agent's folder. `None` until they came.
    pub fn of(agent: &AgentSnapshotPayload, providers: Option<&[ProviderSnapshotEntry]>) -> Self {
        let mut all = providers.into_iter().flatten();
        let provider = all.find(|entry| entry.provider == agent.provider);
        let is_loading = provider.map_or(providers.is_none(), |provider| {
            provider.status == ProviderSnapshotEntryStatus::Loading
        });
        let runs = Runs::of(agent);
        let chosen = Chosen::of(provider, runs);
        let listed = provider.and_then(|provider| provider.modes.as_ref());
        let modes = agent.available_modes.iter().map(|mode| Mode {
            id: mode.id.clone(),
            label: mode_label(&mode.id, Some(&mode.label)),
            description: mode.description.clone(),
            sign: ModeSign::of(listed.into_iter().flatten().find(|one| one.id == mode.id)),
        });
        Self {
            runs: runs.model.or(runs.chosen_model).map(Into::into),
            models: Offer::own(providers, &agent.provider, chosen.model.as_deref()),
            model: model_name(provider, chosen.model.as_deref(), is_loading),
            chosen,
            modes: modes.collect(),
            mode: agent.current_mode_id.clone(),
            options: options(agent),
        }
    }

    /// The mode to show. Without a known one it is the first.
    pub fn mode(&self) -> Option<&Mode> {
        let chosen = self.mode.as_ref();
        let chosen = self.modes.iter().find(|mode| Some(&mode.id) == chosen);
        chosen.or_else(|| self.modes.first())
    }

    pub fn parts(&self) -> Parts {
        Parts {
            model: true,
            thinking: !self.chosen.levels.is_empty(),
            mode: !self.modes.is_empty(),
            options: self.options.iter().map(Shape::width).collect(),
        }
    }

    /// The mode after this one.
    pub fn next_mode(&self) -> Option<Choice> {
        let ids: Vec<_> = self.modes.iter().map(|mode| &*mode.id).collect();
        let next = next(&ids, self.mode.as_deref())?;
        Some(Choice::Mode(next.into()))
    }

    /// The level of thinking after this one.
    pub fn next_level(&self) -> Option<Choice> {
        let levels = self.chosen.levels.iter();
        let ids: Vec<_> = levels.map(|level| &*level.id).collect();
        let next = next(&ids, self.chosen.level.as_deref())?;
        Some(Choice::Thinking(next.into()))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn agent() -> AgentSnapshotPayload {
        let agent = json!({
            "id": "a", "provider": "own", "cwd": "/", "model": "fast",
            "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z",
            "lastUserMessageAt": null, "status": "idle", "title": null, "labels": {},
            "capabilities": {
                "supportsStreaming": true, "supportsSessionPersistence": true,
                "supportsDynamicModes": true, "supportsMcpServers": true,
                "supportsReasoningStream": true, "supportsToolInvocations": true,
            },
            "currentModeId": "plan", "persistence": null, "pendingPermissions": [],
            "availableModes": [
                { "id": "build", "label": "Build Things" }, { "id": "plan", "label": "Plan" },
                { "id": "own", "label": "Own" },
            ],
        });
        serde_json::from_value(agent).unwrap()
    }

    fn providers() -> Vec<ProviderSnapshotEntry> {
        let entry = json!({
            "provider": "own", "status": "ready", "enabled": true,
            "models": [{
                "provider": "own", "id": "fast", "label": "Fast One",
                "thinkingOptions": [{ "id": "low", "label": "Low" }, { "id": "high", "label": "High" }],
                "defaultThinkingOptionId": "low",
            }],
            "modes": [
                { "id": "build", "label": "Build Things", "icon": "ShieldOff" },
                { "id": "plan", "label": "Plan" },
            ],
        });
        vec![serde_json::from_value(entry).unwrap()]
    }

    #[test]
    fn an_agent_shows_what_it_has() {
        let shown = Controls::of(&agent(), Some(&providers()));
        assert_eq!(shown.model, "Fast One");
        assert_eq!(shown.chosen.level_name(), Some("Low"));
        assert_eq!(shown.mode().unwrap().id, "plan");
        assert_eq!(shown.modes[0].label, "Build things");
        let signs: Vec<_> = shown.modes.iter().map(|mode| mode.sign).collect();
        assert_eq!(signs, [ModeSign::Off, ModeSign::Check, ModeSign::Robot]);
        assert_eq!(shown.next_mode(), Some(Choice::Mode("own".into())));
        assert_eq!(shown.next_level(), Some(Choice::Thinking("high".into())));
    }

    #[test]
    fn before_the_providers_came_it_shows_what_the_agent_says() {
        let shown = Controls::of(&agent(), None);
        assert_eq!(shown.model, "Loading...");
        assert_eq!(shown.mode().unwrap().sign, ModeSign::Robot);
        assert_eq!(shown.next_level(), None);
        assert!(!shown.parts().thinking);
        // A provider that the daemon does not know loads nothing.
        assert_eq!(Controls::of(&agent(), Some(&[])).model, "Select model");
    }
}
