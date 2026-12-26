//! What the user chose last for new agents, for the next one. In Paseo's shape.

use std::collections::BTreeMap;

use paseo_protocol::ProviderSnapshotEntry;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The choices of the user, by the providers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LastUsed {
    /// The one that the user chose last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider_preferences: Option<BTreeMap<String, Choices>>,
    /// An older Paseo wrote this. It has to stay for a newer one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    favorite_models: Option<Vec<Favorite>>,
    /// These two are for a new workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    isolation: Option<Isolation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    launch_target: Option<LaunchTarget>,
}

/// What the user chose last for one provider.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Choices {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// By the models.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_by_model: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<BTreeMap<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Favorite {
    provider: String,
    model_id: String,
}

/// Where the agents of a new workspace work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Isolation {
    /// In the folder of the project.
    Local,
    /// In a new worktree.
    Worktree,
}

/// What a new workspace starts with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[serde(deny_unknown_fields)]
pub enum LaunchTarget {
    Chat {},
    /// In Paseo, a terminal without a profile has the profile "blank".
    Terminal {
        profile_id: String,
    },
}

/// The shape that the first versions of Paseo wrote.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Old {
    #[serde(default, rename = "workingDir")]
    _working_dir: Option<String>,
    #[serde(default, rename = "serverId")]
    _server_id: Option<String>,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    provider_preferences: Option<BTreeMap<String, OldChoices>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OldChoices {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    thinking_option_id: Option<String>,
}

impl From<Old> for LastUsed {
    fn from(old: Old) -> Self {
        let choices = |old: OldChoices| Choices {
            thinking_by_model: old
                .model
                .clone()
                .zip(old.thinking_option_id)
                .map(|own| [own].into()),
            model: old.model,
            mode: old.mode,
            options: None,
        };
        let all = old.provider_preferences.map(|all| {
            let all = all.into_iter();
            all.map(|(provider, old)| (provider, choices(old)))
                .collect()
        });
        Self {
            provider: old.provider,
            provider_preferences: all,
            ..Self::default()
        }
    }
}

/// Paseo called the options otherwise before 0.15.
fn rename_options(kept: &mut Value) {
    let all = kept["providerPreferences"].as_object_mut();
    for choices in all.into_iter().flat_map(|all| all.values_mut()) {
        let Some(choices) = choices.as_object_mut() else {
            continue;
        };
        if let Some(options) = choices.remove("featureValues") {
            choices.entry("options").or_insert(options);
        }
    }
}

impl LastUsed {
    /// The name to keep them under.
    pub const NAME: &str = "@paseo:create-agent-preferences";

    /// Starts anew where it does not understand something, as Paseo does.
    pub fn read(kept: Option<&str>) -> Self {
        let kept = kept.and_then(|kept| serde_json::from_str::<Value>(kept).ok());
        let Some(mut kept) = kept.filter(Value::is_object) else {
            return Self::default();
        };
        if let Ok(old) = serde_json::from_value::<Old>(kept.clone()) {
            return old.into();
        }
        rename_options(&mut kept);
        let mut read: Self = serde_json::from_value(kept).unwrap_or_default();
        read.rename_fast_mode();
        read
    }

    /// Codex had a switch for it before it had tiers.
    fn rename_fast_mode(&mut self) {
        let all = self.provider_preferences.as_mut();
        let codex = all.and_then(|all| all.get_mut("codex"));
        let Some(options) = codex.and_then(|codex| codex.options.as_mut()) else {
            return;
        };
        if let Some(Value::Bool(is_fast)) = options.remove("fast_mode") {
            let tier = if is_fast { "fast" } else { "default" };
            options
                .entry("service_tier".into())
                .or_insert_with(|| tier.into());
        }
    }

    pub fn write(&self) -> String {
        serde_json::to_string(self).expect("choices can be written")
    }

    pub const fn isolation(&self) -> Option<Isolation> {
        self.isolation
    }

    pub fn choose_isolation(&mut self, isolation: Isolation) {
        self.isolation = Some(isolation);
    }

    pub const fn launch_target(&self) -> Option<&LaunchTarget> {
        self.launch_target.as_ref()
    }

    pub fn choose_launch_target(&mut self, target: LaunchTarget) {
        self.launch_target = Some(target);
    }

    pub(crate) fn of(&self, provider: &str) -> Option<&Choices> {
        self.provider_preferences.as_ref()?.get(provider)
    }

    /// The choices for a provider, which is the last one from now on.
    pub(crate) fn change(&mut self, provider: &str) -> &mut Choices {
        self.provider = Some(provider.into());
        let all = self.provider_preferences.get_or_insert_default();
        all.entry(provider.into()).or_default()
    }
}

impl LastUsed {
    /// Forgets the mode of a provider that has no such mode any more.
    pub(crate) fn forget_mode_without(
        &mut self,
        provider: &str,
        entry: Option<&ProviderSnapshotEntry>,
    ) {
        let all = self.provider_preferences.as_mut();
        let Some(choices) = all.and_then(|all| all.get_mut(provider)) else {
            return;
        };
        let mut modes = entry
            .and_then(|entry| entry.modes.as_ref())
            .into_iter()
            .flatten();
        let is_there = |mode: &String| modes.any(|one| one.id == *mode);
        if !choices.mode.as_ref().is_some_and(is_there) {
            choices.mode = None;
        }
    }
}

impl Choices {
    pub(crate) fn choose_all(&mut self, options: &BTreeMap<String, Value>) {
        let all = self.options.get_or_insert_default();
        all.extend(options.clone());
        all.retain(|_, value| !value.is_null());
    }

    pub(crate) fn think(&mut self, model: &str, level: &str) {
        let all = self.thinking_by_model.get_or_insert_default();
        all.insert(model.into(), level.into());
    }

    /// Null forgets it.
    pub(crate) fn choose(&mut self, key: &str, value: &Value) {
        let all = self.options.get_or_insert_default();
        all.insert(key.into(), value.clone());
        all.retain(|_, value| !value.is_null());
    }
}

/// Mostly Paseo's own cases.
#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(kept: &Value) -> LastUsed {
        LastUsed::read(Some(&kept.to_string()))
    }

    fn written(last: &LastUsed) -> Value {
        serde_json::from_str(&last.write()).unwrap()
    }

    #[test]
    fn it_keeps_what_it_read() {
        let kept = json!({
            "provider": "codex",
            "providerPreferences": { "codex": {
                "model": "m", "mode": "auto", "thinkingByModel": { "m": "high" },
                "options": { "sandbox": { "network": true }, "service_tier": "fast" },
            } },
            "favoriteModels": [{ "provider": "claude", "modelId": "x" }],
            "isolation": "worktree",
            "launchTarget": { "kind": "terminal", "profileId": "p" },
        });
        assert_eq!(written(&read(&kept)), kept);
        let chat = json!({ "launchTarget": { "kind": "chat" } });
        assert_eq!(written(&read(&chat)), chat);
    }

    #[test]
    fn it_starts_anew_where_it_does_not_understand() {
        for kept in [None, Some(""), Some("7"), Some("[]")] {
            assert_eq!(LastUsed::read(kept), LastUsed::default());
        }
        for kept in [
            json!({ "provider": "codex", "news": 1 }),
            json!({ "provider": 7 }),
            json!({ "providerPreferences": { "codex": { "news": 1 } } }),
            json!({ "isolation": "cloud" }),
            json!({ "launchTarget": { "kind": "terminal" } }),
            json!({ "launchTarget": { "kind": "browser" } }),
        ] {
            assert_eq!(read(&kept), LastUsed::default(), "{kept}");
        }
    }

    #[test]
    fn older_shapes_still_count() {
        let old = json!({
            "workingDir": "/repo", "serverId": "s", "provider": "codex",
            "providerPreferences": {
                "codex": { "model": "m", "mode": "auto", "thinkingOptionId": "high" },
                "claude": { "thinkingOptionId": "high" },
            },
        });
        let new = json!({
            "provider": "codex",
            "providerPreferences": {
                "codex": { "model": "m", "mode": "auto", "thinkingByModel": { "m": "high" } },
                "claude": {},
            },
        });
        assert_eq!(written(&read(&old)), new);
        let of = |choices: Value| {
            let kept = json!({ "providerPreferences": { "codex": choices } });
            read(&kept).of("codex").unwrap().options.clone().unwrap()
        };
        let tier = |tier: &str| BTreeMap::from([("service_tier".to_owned(), tier.into())]);
        let fast = json!({ "featureValues": { "fast_mode": true } });
        assert_eq!(of(fast), tier("fast"));
        assert_eq!(
            of(json!({ "options": { "fast_mode": false } })),
            tier("default")
        );
        let both = json!({ "options": { "fast_mode": false, "service_tier": "fast" } });
        assert_eq!(of(both), tier("fast"));
        assert_eq!(of(json!({ "options": { "fast_mode": "no" } })), [].into());
    }

    #[test]
    fn choices_add_to_each_other() {
        let mut last = LastUsed::default();
        last.change("codex").model = Some("m".into());
        last.change("claude").think("x", "high");
        let codex = last.change("codex");
        codex.think("m", "low");
        codex.choose("plan_mode", &true.into());
        codex.choose("service_tier", &"fast".into());
        codex.choose("plan_mode", &Value::Null);
        let wanted = json!({
            "provider": "codex",
            "providerPreferences": {
                "claude": { "thinkingByModel": { "x": "high" } },
                "codex": {
                    "model": "m", "thinkingByModel": { "m": "low" },
                    "options": { "service_tier": "fast" },
                },
            },
        });
        assert_eq!(written(&last), wanted);
    }
}
