//! The web address of a Codex that the user added, which stands in for OpenAI's.

use serde_json::{Map, Value, json};

use super::server::Server;
use crate::adapters::child::Refusal;
use crate::adapters::program::Launch;

/// What Codex itself calls some places where models run.
const CODEX_OWN: [&str; 6] = [
    "openai",
    "ollama",
    "lmstudio",
    "amazon-bedrock",
    "amazon-bedrock-runtime",
    "gcp",
];

#[derive(Debug, PartialEq)]
pub struct Endpoint {
    /// New conversations have this one.
    name: String,
    /// What Codex has to know of it, also under the name in older conversations.
    entries: Map<String, Value>,
}

impl Endpoint {
    /// `None` if the settings of this provider name no address.
    pub fn of(id: &str, label: &str, launch: &Launch) -> Option<Self> {
        let address = launch.setting("OPENAI_BASE_URL")?.trim();
        let address = address.trim_end_matches('/');
        if address.is_empty() {
            return None;
        }
        let address = match address.ends_with("/v1") {
            true => address.to_owned(),
            false => format!("{address}/v1"),
        };
        let mut entry = json!({ "name": label, "base_url": address, "wire_api": "responses" });
        let key = launch.setting("OPENAI_API_KEY");
        if key.is_some_and(|key| !key.trim().is_empty()) {
            entry["env_key"] = "OPENAI_API_KEY".into();
            entry["requires_openai_auth"] = false.into();
        }
        // No provider's name has a colon, so this one is never another's.
        let name = format!("paseo:{id}");
        let mut entries = Map::from_iter([(name.clone(), entry.clone())]);
        if !CODEX_OWN.contains(&id) {
            entries.insert(id.into(), entry);
        }
        Some(Self { name, entries })
    }

    /// The conversations with these are this provider's.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub fn add_to(&self, config: &mut Map<String, Value>) {
        config.insert("model_provider".into(), self.name.as_str().into());
        config.insert("model_providers".into(), self.entries.clone().into());
    }

    /// Lets a saved conversation go on under the name that it has. Another provider's gets this
    /// one's, so that Codex can refuse it.
    pub async fn resume(
        &self,
        server: &Server,
        thread: &str,
        params: &mut Value,
    ) -> Result<(), Refusal> {
        let about = json!({ "threadId": thread, "includeTurns": false });
        let saved = server.ask("thread/read", about).await?;
        let saved = saved["thread"]["modelProvider"].as_str();
        let name = saved.filter(|name| self.entries.contains_key(*name));
        let name = name.unwrap_or(&self.name);
        params["modelProvider"] = name.into();
        params["config"]["model_provider"] = name.into();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn endpoint(id: &str, variables: &[(&str, &str)]) -> Option<Value> {
        let variables = variables
            .iter()
            .map(|&(name, value)| (name.into(), value.into()));
        let launch = Launch::new("codex", None, BTreeMap::from_iter(variables));
        let mut config = Map::new();
        Endpoint::of(id, "My Codex", &launch)?.add_to(&mut config);
        Some(config.into())
    }

    #[test]
    fn codex_hears_of_the_address_and_the_key() {
        let key = ("OPENAI_API_KEY", "a key");
        for address in ["https://a.example/v1", " https://a.example// "] {
            let entry = json!({
                "name": "My Codex",
                "base_url": "https://a.example/v1",
                "wire_api": "responses",
                "env_key": "OPENAI_API_KEY",
                "requires_openai_auth": false,
            });
            let expected = json!({
                "model_provider": "paseo:mine",
                "model_providers": { "paseo:mine": entry, "mine": entry },
            });
            let found = endpoint("mine", &[("OPENAI_BASE_URL", address), key]);
            assert_eq!(found, Some(expected));
        }
        assert_eq!(endpoint("mine", &[("OPENAI_BASE_URL", " "), key]), None);
        assert_eq!(endpoint("mine", &[key]), None);
    }

    #[test]
    fn it_never_takes_the_place_of_one_that_codex_has() {
        let found = endpoint("ollama", &[("OPENAI_BASE_URL", "http://a.example")]).unwrap();
        let entry = json!({
            "name": "My Codex", "base_url": "http://a.example/v1", "wire_api": "responses",
        });
        assert_eq!(found["model_providers"], json!({ "paseo:ollama": entry }));
    }
}
