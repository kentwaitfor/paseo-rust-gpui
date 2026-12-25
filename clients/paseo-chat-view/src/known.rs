//! What a chat needs to know from elsewhere, to call things by their names.

use std::collections::HashMap;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known {
    /// Where the agent works.
    pub folder: Option<String>,
    /// The titles of other agents, by their IDs.
    pub agents: HashMap<String, String>,
    pub providers: HashMap<String, Provider>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provider {
    pub label: String,
    /// The labels of its models, by their IDs.
    pub models: HashMap<String, String>,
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
