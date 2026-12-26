//! All that there is to choose for one agent.

use paseo_client::directory::Choice;
use paseo_protocol::{
    AgentMode, AgentSnapshotPayload, ProviderSnapshotEntry, ProviderSnapshotEntryStatus,
};

use crate::models::Offer;
use crate::own_options::Available;
use crate::switching::{Staged, find, usual_mode};

use super::options::shapes;
use super::{Chosen, Parts, Runs, Shape, mode_label, model_name, next, options};

/// A way for an agent to work, such as asking before it changes anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub sign: ModeSign,
    /// The agent does everything without asking.
    pub is_unattended: bool,
    /// The agent changes nothing in it.
    pub only_plans: bool,
}

impl Mode {
    /// `listed` is what the provider says of it, if it lists it.
    fn new(mode: &AgentMode, listed: Option<&AgentMode>) -> Self {
        let is_plan = mode.id == "plan" || mode.id.ends_with("#plan");
        Self {
            id: mode.id.clone(),
            label: mode_label(&mode.id, Some(&mode.label)),
            description: mode.description.clone(),
            sign: ModeSign::of(listed),
            is_unattended: is_unattended(mode, listed),
            only_plans: is_plan || mode.color_tier.as_deref() == Some("planning"),
        }
    }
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
    fn of(mode: Option<&AgentMode>) -> Self {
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

/// `listed` is what the provider says of the mode, if it lists it.
fn is_unattended(mode: &AgentMode, listed: Option<&AgentMode>) -> bool {
    let said = mode.is_unattended;
    said.or(listed.and_then(|mode| mode.is_unattended))
        .unwrap_or_else(|| {
            // Older daemons only say how the mode looks.
            let look = listed.and_then(|mode| mode.color_tier.as_ref());
            look.or(mode.color_tier.as_ref())
                .is_some_and(|look| look == "dangerous")
        })
}

fn name(
    providers: Option<&[ProviderSnapshotEntry]>,
    provider: Option<&ProviderSnapshotEntry>,
    chosen: &Chosen,
) -> String {
    let is_loading = provider.map_or(providers.is_none(), |provider| {
        provider.status == ProviderSnapshotEntryStatus::Loading
    });
    model_name(provider, chosen.model.as_deref(), is_loading)
}

/// All modes of a provider.
fn modes_of(provider: Option<&ProviderSnapshotEntry>) -> Vec<Mode> {
    let modes = provider.and_then(|provider| provider.modes.as_ref());
    let modes = modes.into_iter().flatten();
    modes.map(|mode| Mode::new(mode, Some(mode))).collect()
}

/// What is chosen for an agent that is not there yet. Empty where nothing is.
pub(crate) struct Drafted<'a> {
    pub providers: Option<&'a [ProviderSnapshotEntry]>,
    /// The models are still to come.
    pub is_loading: bool,
    pub provider: &'a str,
    pub model: &'a str,
    pub thinking: &'a str,
    pub mode: &'a str,
    pub options: &'a Available,
}

fn usual_mode_of(provider: Option<&ProviderSnapshotEntry>) -> Option<String> {
    provider?.default_mode_id.clone()?
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Controls {
    /// Only a new agent can be without one, until the user picks a model.
    pub has_provider: bool,
    /// The name of the model.
    pub model: String,
    /// All that it could have instead.
    pub models: Offer,
    /// It, and how much it thinks.
    pub chosen: Chosen,
    pub modes: Vec<Mode>,
    /// The mode that the agent says it is in.
    pub mode: Option<String>,
    /// The mode that the provider starts agents in.
    pub usual_mode: Option<String>,
    pub options: Vec<Shape>,
}

impl Controls {
    /// `providers` are those that are known for the agent's folder. `None` until they came.
    /// `can_switch` offers the models of all of them, and otherwise only those of the agent's own.
    pub fn of(
        agent: &AgentSnapshotPayload,
        providers: Option<&[ProviderSnapshotEntry]>,
        can_switch: bool,
    ) -> Self {
        let provider = find(providers, &agent.provider);
        let chosen = Chosen::of(provider, Runs::of(agent));
        let offer = if can_switch { Offer::all } else { Offer::own };
        let listed = provider.and_then(|provider| provider.modes.as_ref());
        let modes = agent.available_modes.iter().map(|mode| {
            let mut listed = listed.into_iter().flatten();
            Mode::new(mode, listed.find(|one| one.id == mode.id))
        });
        Self {
            has_provider: true,
            models: offer(providers, &agent.provider, chosen.model.as_deref()),
            model: name(providers, provider, &chosen),
            chosen,
            modes: modes.collect(),
            mode: agent.current_mode_id.clone(),
            usual_mode: usual_mode_of(provider),
            options: options(agent),
        }
    }

    /// The same for the provider that the user goes on with.
    pub fn staged(staged: &Staged, providers: Option<&[ProviderSnapshotEntry]>) -> Self {
        let provider = find(providers, &staged.provider);
        let chosen = Chosen::of(provider, staged.runs());
        let mode = staged.mode.as_deref();
        let options = staged.options();
        Self {
            has_provider: true,
            models: Offer::all(providers, &staged.provider, chosen.model.as_deref()),
            model: name(providers, provider, &chosen),
            chosen,
            modes: modes_of(provider),
            mode: mode.or(provider.and_then(usual_mode)).map(Into::into),
            usual_mode: usual_mode_of(provider),
            options: shapes(&options.controls, |key| options.options.get(key)),
        }
    }

    /// The same for an agent that is not there yet.
    pub(crate) fn drafted(draft: &Drafted<'_>) -> Self {
        let text = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
        let provider = find(draft.providers, draft.provider);
        let chosen = Chosen::exactly(provider, draft.model, draft.thinking);
        Self {
            has_provider: !draft.provider.is_empty(),
            models: Offer::all(draft.providers, draft.provider, chosen.model.as_deref()),
            model: model_name(provider, chosen.model.as_deref(), draft.is_loading),
            chosen,
            modes: modes_of(provider),
            mode: text(draft.mode),
            usual_mode: usual_mode_of(provider),
            options: shapes(&draft.options.controls, |key| {
                draft.options.options.get(key)
            }),
        }
    }

    /// The mode to show. Without a known one it is the first.
    pub fn mode(&self) -> Option<&Mode> {
        let chosen = self.mode.as_ref();
        let chosen = self.modes.iter().find(|mode| Some(&mode.id) == chosen);
        chosen.or_else(|| self.modes.first())
    }

    /// The mode that only plans, and the one to go on with after it. `None` without one of them.
    pub fn plan_mode(&self) -> Option<(&Mode, &Mode)> {
        let plan = self.modes.iter().find(|mode| mode.only_plans)?;
        let mut others = self.modes.iter().filter(|mode| !mode.only_plans);
        let first = others.clone().next();
        let usual = others.find(|mode| self.usual_mode.as_ref() == Some(&mode.id));
        Some((plan, usual.or(first)?))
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
        let shown = Controls::of(&agent(), Some(&providers()), false);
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
    fn a_mode_can_be_unattended() {
        let mode = |more: serde_json::Value| {
            let mut mode = json!({ "id": "own", "label": "Own" });
            let more = more.as_object().unwrap().clone();
            mode.as_object_mut().unwrap().extend(more);
            serde_json::from_value::<AgentMode>(mode).unwrap()
        };
        let (usual, says_no) = (mode(json!({})), mode(json!({ "isUnattended": false })));
        let says_yes = mode(json!({ "isUnattended": true }));
        let looks_so = mode(json!({ "colorTier": "dangerous" }));
        assert!(!is_unattended(&usual, None));
        assert!(is_unattended(&says_yes, Some(&says_no)));
        assert!(!is_unattended(&says_no, Some(&says_yes)));
        assert!(is_unattended(&usual, Some(&says_yes)));
        assert!(is_unattended(&looks_so, Some(&usual)));
        assert!(!is_unattended(&looks_so, Some(&says_no)));
    }

    #[test]
    fn before_the_providers_came_it_shows_what_the_agent_says() {
        let shown = Controls::of(&agent(), None, false);
        assert_eq!(shown.model, "Loading...");
        assert_eq!(shown.mode().unwrap().sign, ModeSign::Robot);
        assert_eq!(shown.next_level(), None);
        assert!(!shown.parts().thinking);
        // A provider that the daemon does not know loads nothing.
        assert_eq!(
            Controls::of(&agent(), Some(&[]), false).model,
            "Select model"
        );
    }
}
