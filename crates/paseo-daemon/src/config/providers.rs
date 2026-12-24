//! The providers in `config.json`, in Paseo's form.

use std::collections::BTreeMap;

use anyhow::{Context, bail, ensure};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Map, Value};

/// Providers that come with Paseo. This daemon does not have them all yet.
const BUILT_IN: [&str; 6] = ["claude", "codex", "copilot", "opencode", "pi", "omp"];
/// The base of every program that speaks the Agent Client Protocol.
const ACP: &str = "acp";

/// What the user changed about a provider, or a provider that they made out of another one.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderSettings {
    /// The provider that this one is made of.
    pub extends: Option<String>,
    pub label: Option<String>,
    pub description: Option<String>,
    /// Another program with its first arguments.
    pub command: Option<Vec<String>>,
    pub env: Option<BTreeMap<String, String>>,
    pub options: Option<Map<String, Value>>,
    /// The older name of `options`.
    pub params: Option<Map<String, Value>>,
    /// Instead of the provider's models.
    pub models: Vec<ModelSettings>,
    pub additional_models: Vec<ModelSettings>,
    pub shown_models: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSettings {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub is_default: Option<bool>,
    pub thinking_options: Option<Vec<ThinkingSettings>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingSettings {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    #[serde(default)]
    pub is_default: bool,
}

pub fn read(saved: Option<&Value>) -> anyhow::Result<IndexMap<String, ProviderSettings>> {
    let mut providers = IndexMap::new();
    for (id, saved) in modern_all(saved) {
        let settings: ProviderSettings =
            serde_json::from_value(saved).with_context(|| format!("provider \"{id}\""))?;
        check(&id, &settings)?;
        providers.insert(id, settings);
    }
    Ok(providers)
}

/// The settings of all providers in today's form.
pub fn modern_all(saved: Option<&Value>) -> Map<String, Value> {
    let saved = saved.and_then(Value::as_object).into_iter().flatten();
    let modern = saved.filter_map(|(id, saved)| {
        let modern = modern(saved.clone());
        if modern.is_none() {
            tracing::warn!(id, "settings of an older Paseo are left out");
        }
        Some((id.clone(), modern?))
    });
    modern.collect()
}

/// Older settings say in an object how they change the command. `None` if they only add to it,
/// which Paseo does not support any more.
fn modern(mut saved: Value) -> Option<Value> {
    if saved["command"].is_object() {
        let command = saved["command"].take();
        match command["mode"].as_str() {
            Some("append") => return None,
            Some("replace") => saved["command"] = command["argv"].clone(),
            _ => {}
        }
    }
    Some(saved)
}

fn check(id: &str, settings: &ProviderSettings) -> anyhow::Result<()> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let named = id.starts_with(|c: char| c.is_ascii_lowercase()) && id.chars().all(plain);
    ensure!(
        named,
        "Provider ID \"{id}\" must match /^[a-z][a-z0-9-]*$/."
    );
    if let Some(command) = &settings.command {
        let whole = !command.is_empty() && command.iter().all(|part| !part.is_empty());
        ensure!(whole, "provider \"{id}\" has an empty command");
    }
    let Some(base) = &settings.extends else {
        return Ok(());
    };
    let labeled = settings
        .label
        .as_ref()
        .is_some_and(|label| !label.is_empty());
    if !BUILT_IN.contains(&id) && !labeled {
        bail!("Custom provider \"{id}\" must declare label.");
    }
    if base == ACP {
        ensure!(
            settings.command.is_some(),
            "Provider \"{id}\" extending \"acp\" must declare command."
        );
    } else if !BUILT_IN.contains(&base.as_str()) {
        bail!("Provider \"{id}\" extends unknown provider \"{base}\".");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn error(saved: Value) -> String {
        format!("{:#}", read(Some(&saved)).unwrap_err())
    }

    #[test]
    fn providers_keep_their_order_and_old_commands_still_count() {
        let saved = json!({
            "work": { "extends": "claude", "label": "Work", "env": { "A": "b" }, "order": 3 },
            "codex": { "command": { "mode": "replace", "argv": ["my-codex", "-x"] } },
            "claude": { "command": { "mode": "append", "args": ["-y"] } },
        });
        let read = read(Some(&saved)).unwrap();
        assert_eq!(read.keys().collect::<Vec<_>>(), ["work", "codex"]);
        assert_eq!(read["work"].env.as_ref().unwrap()["A"], "b");
        let command = read["codex"].command.as_deref().unwrap();
        assert_eq!(command, ["my-codex", "-x"]);
    }

    #[test]
    fn a_provider_that_cannot_work_is_refused() {
        let unknown = error(json!({ "x": { "extends": "y", "label": "X" } }));
        assert_eq!(unknown, "Provider \"x\" extends unknown provider \"y\".");
        let unnamed = error(json!({ "x": { "extends": "claude" } }));
        assert_eq!(unnamed, "Custom provider \"x\" must declare label.");
        assert!(error(json!({ "X": {} })).starts_with("Provider ID"));
        assert!(error(json!({ "x": { "command": [] } })).contains("empty command"));
        assert!(error(json!({ "x": { "env": { "A": 1 } } })).starts_with("provider \"x\""));
    }
}
