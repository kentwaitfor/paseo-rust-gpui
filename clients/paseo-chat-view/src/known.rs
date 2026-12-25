//! What a chat needs to know from elsewhere, to call things by their names.

use std::collections::HashMap;
use std::sync::Arc;

use paseo_protocol::ProviderSnapshotEntry;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known {
    /// Where the agent works.
    pub folder: Option<String>,
    /// The commands of its provider, without the slash. In a reply they are links that write them into the box.
    pub commands: Vec<String>,
    /// The other agents, by their IDs.
    pub agents: HashMap<String, Colleague>,
    pub providers: Arc<HashMap<String, Provider>>,
}

/// Another agent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Colleague {
    pub title: Option<String>,
    pub provider: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provider {
    pub label: String,
    /// The labels of its models, by their IDs.
    pub models: HashMap<String, String>,
}

impl Provider {
    /// What a daemon calls its providers, by their IDs.
    pub fn all(told: &[ProviderSnapshotEntry]) -> HashMap<String, Self> {
        let named = told.iter().map(|entry| {
            let models = entry.models.iter().flatten();
            let own = Self {
                label: entry.label.as_ref().unwrap_or(&entry.provider).clone(),
                models: models
                    .map(|model| (model.id.clone(), model.label.clone()))
                    .collect(),
            };
            (entry.provider.clone(), own)
        });
        named.collect()
    }
}

impl Known {
    pub(crate) fn provider<'a>(&'a self, id: &'a str) -> &'a str {
        self.providers.get(id).map_or(id, |own| &own.label)
    }

    /// Such as "Claude (Opus)".
    pub(crate) fn with_model(&self, id: &str, model: Option<&str>) -> String {
        let provider = self.provider(id);
        let Some(model) = model.filter(|model| !model.is_empty()) else {
            return provider.into();
        };
        let models = self.providers.get(id).map(|own| &own.models);
        let label = models.and_then(|models| models.get(model));
        format!("{provider} ({})", label.map_or(model, String::as_str))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn providers_and_models_are_called_by_their_names() {
        let told = json!([
            { "provider": "a", "status": "ready", "label": "Agents", "models": [
                { "provider": "a", "id": "m1", "label": "Model 1" },
            ] },
            { "provider": "b", "status": "loading" },
        ]);
        let told: Vec<ProviderSnapshotEntry> = serde_json::from_value(told).unwrap();
        let known = Known {
            providers: Arc::new(Provider::all(&told)),
            ..Known::default()
        };
        assert_eq!(known.with_model("a", Some("m1")), "Agents (Model 1)");
        assert_eq!(known.with_model("a", Some("m2")), "Agents (m2)");
        assert_eq!([known.provider("b"), known.provider("c")], ["b", "c"]);
    }
}
