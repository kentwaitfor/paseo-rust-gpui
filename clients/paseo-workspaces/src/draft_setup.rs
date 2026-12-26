//! What a new agent starts with if its tab came from another agent, such as by forking its chat.

use paseo_client::directory::Agent;
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftSetup {
    pub provider: String,
    /// Where the agent will work, also if this is not the folder of the workspace.
    pub folder: String,
    pub mode: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub options: Map<String, Value>,
    pub system_prompt: Option<String>,
}

fn text(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.into())
}

impl DraftSetup {
    /// As this agent works now. `None` if it has no provider.
    pub fn of(agent: &Agent) -> Option<Self> {
        let said = &agent.said;
        let runs = said.runtime_info.as_ref();
        let now = |own: Option<&String>, running: Option<&Option<Option<String>>>| {
            let running = running.and_then(|value| value.as_ref()?.as_ref());
            own.or(running).cloned()
        };
        let thinking = said.thinking_option_id.as_ref().and_then(Option::as_ref);
        let options = said.options.iter().flatten();
        (!said.provider.is_empty()).then(|| Self {
            provider: said.provider.clone(),
            folder: said.cwd.clone(),
            mode: now(
                said.current_mode_id.as_ref(),
                runs.map(|runs| &runs.mode_id),
            ),
            model: now(said.model.as_ref(), runs.map(|runs| &runs.model)),
            thinking: now(thinking, runs.map(|runs| &runs.thinking_option_id)),
            options: options
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            system_prompt: None,
        })
    }

    /// As it is kept. `None` without a provider and a folder.
    pub fn read(kept: &Value) -> Option<Self> {
        Some(Self {
            provider: text(&kept["provider"])?,
            folder: text(&kept["cwd"])?,
            mode: text(&kept["modeId"]),
            model: text(&kept["model"]),
            thinking: text(&kept["thinkingOptionId"]),
            options: kept["providerOptions"]
                .as_object()
                .cloned()
                .unwrap_or_default(),
            system_prompt: text(&kept["systemPrompt"]),
        })
    }

    pub(crate) fn write(&self) -> Value {
        let mut kept = json!({
            "provider": self.provider, "cwd": self.folder, "modeId": self.mode, "model": self.model,
            "thinkingOptionId": self.thinking, "providerOptions": self.options,
        });
        if let Some(prompt) = &self.system_prompt {
            kept["systemPrompt"] = prompt.as_str().into();
        }
        kept
    }
}
