//! What OpenCode offers in a folder.

use std::time::Duration;

use paseo_core::agents::{Catalog, Command, CommandKind, Mode, Model, Thinking};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep, timeout_at};

use super::http::{Api, Failure};
use super::wire::{self, Answer, ModelRef};
use crate::providers::ProviderError;

/// A model's usual way of thinking. OpenCode wants to hear nothing then.
pub const USUAL: &str = "default";

/// How long OpenCode may take to open a folder.
const OPEN_LIMIT: Duration = Duration::from_secs(30);
/// How long one look at the folder may take.
const LOOK_LIMIT: Duration = Duration::from_secs(5);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The query that names a folder.
pub const FOLDER: &str = "location[directory]";

async fn list<T: serde::de::DeserializeOwned>(
    api: &Api,
    path: &str,
    cwd: &str,
) -> Result<T, Failure> {
    let answer: Answer<T> = api.get(path, &[(FOLDER, cwd)]).await?;
    Ok(answer.data)
}

/// Waits until OpenCode knows the folder. Before that its lists are empty.
pub async fn ready(api: &Api, cwd: &str) -> Result<(), ProviderError> {
    wait(api, cwd, |plugins| Ok(!plugins.is_empty())).await
}

/// Waits until Paseo's plugin works in the folder.
pub async fn plugin_ready(api: &Api, cwd: &str) -> Result<(), ProviderError> {
    wait(api, cwd, |plugins| {
        let Some(ours) = plugins.iter().find(|plugin| plugin["id"] == "paseo") else {
            return Ok(false);
        };
        let state = &ours["state"];
        if state["status"] == "failed" {
            let why = state["error"].as_str().unwrap_or_default();
            let why = format!("OpenCode Paseo tool bridge plugin failed: {why}");
            return Err(ProviderError(why));
        }
        Ok(state["status"] == "active")
    })
    .await
}

async fn wait(
    api: &Api,
    cwd: &str,
    is_ready: impl Fn(&[Value]) -> Result<bool, ProviderError>,
) -> Result<(), ProviderError> {
    let end = Instant::now() + OPEN_LIMIT;
    loop {
        let limit = end.min(Instant::now() + LOOK_LIMIT);
        let look = timeout_at(limit, list::<Vec<Value>>(api, "/api/plugin", cwd)).await;
        if let Ok(plugins) = look
            && is_ready(&plugins?)?
        {
            return Ok(());
        }
        if Instant::now() + LOOK_AGAIN >= end {
            let limit = OPEN_LIMIT.as_millis();
            return Err(ProviderError(format!(
                "OpenCode location {cwd} did not activate within {limit}ms"
            )));
        }
        sleep(LOOK_AGAIN).await;
    }
}

/// The models and modes for new agents.
pub async fn catalog(api: &Api, cwd: &str) -> Result<Catalog, ProviderError> {
    ready(api, cwd).await?;
    let providers = list::<Vec<Value>>(api, "/api/provider", cwd);
    let (providers, models, agents) =
        tokio::join!(providers, models(api, cwd), list(api, "/api/agent", cwd));
    if providers?.is_empty() {
        let why = "OpenCode has no connected providers. Authenticate using opencode auth login.";
        return Err(ProviderError(why.into()));
    }
    let models = models?.into_iter().filter(|model| model.enabled);
    Ok(Catalog {
        models: models.map(describe).collect(),
        modes: choosable(agents?).into_iter().map(with_looks).collect(),
    })
}

pub async fn models(api: &Api, cwd: &str) -> Result<Vec<wire::Model>, Failure> {
    list(api, "/api/model", cwd).await
}

/// The model of a conversation that names none.
pub async fn usual_model(api: &Api, cwd: &str) -> Result<Option<wire::Model>, Failure> {
    list(api, "/api/model/default", cwd).await
}

pub async fn modes(api: &Api, cwd: &str) -> Result<Vec<Mode>, Failure> {
    Ok(choosable(list(api, "/api/agent", cwd).await?))
}

fn choosable(agents: Vec<wire::Agent>) -> Vec<Mode> {
    let own = |agent: &wire::Agent| !agent.hidden && agent.mode != "subagent";
    let modes = agents.into_iter().filter(own).map(|agent| Mode {
        id: agent.id,
        label: agent.name,
        description: agent.description,
        icon: None,
        color_tier: None,
        permission_tier: None,
        unattended: false,
    });
    modes.collect()
}

/// Paseo has looks for OpenCode's own two modes, and knows how much they may do.
fn with_looks(mode: Mode) -> Mode {
    let looks = match mode.id.as_str() {
        "build" => ("Shield", "moderate"),
        "plan" => ("ShieldEllipsis", "planning"),
        _ => return mode,
    };
    Mode {
        icon: Some(looks.0.into()),
        color_tier: Some(looks.1.into()),
        permission_tier: Some(looks.1.into()),
        ..mode
    }
}

fn describe(model: wire::Model) -> Model {
    let window = model.limit.context;
    let metadata = json!({
        "providerId": model.provider,
        "modelId": model.id,
        "supportsAttachments": model.capabilities.input.iter().any(|kind| kind == "image"),
        "supportsToolCall": model.capabilities.tools,
        "contextWindowMaxTokens": window,
    });
    let choice = !model.variants.is_empty();
    let usual = choice.then(|| Thinking {
        id: USUAL.into(),
        label: "Default".into(),
        default: Some(true),
        ..Thinking::default()
    });
    let others = model.variants.into_iter().map(|variant| variant.id);
    let others = others.filter(|id| id != USUAL).map(|id| Thinking {
        label: id.clone(),
        id,
        ..Thinking::default()
    });
    Model {
        id: format!("{}/{}", model.provider, model.id),
        label: model.name,
        context_window: Some(window),
        thinking: usual.into_iter().chain(others).collect(),
        default_thinking: choice.then(|| USUAL.into()),
        metadata: metadata.as_object().cloned().unwrap_or_default(),
        ..Model::default()
    }
}

/// Reads Paseo's name of a model, and how it should think.
pub fn model_ref(name: &str, variant: Option<&str>) -> Result<ModelRef, ProviderError> {
    let parts = name.split_once('/');
    let parts = parts.filter(|(provider, id)| !provider.is_empty() && !id.is_empty());
    let (provider, id) =
        parts.ok_or_else(|| ProviderError("OpenCode model must be provider/model".into()))?;
    let variant = variant.filter(|variant| !variant.is_empty() && *variant != USUAL);
    Ok(ModelRef {
        id: id.into(),
        provider: provider.into(),
        variant: variant.map(str::to_owned),
    })
}

/// What a message can begin with.
pub async fn commands(api: &Api, cwd: &str) -> Result<Vec<Command>, ProviderError> {
    ready(api, cwd).await?;
    let (commands, skills) = tokio::join!(
        list::<Vec<wire::Named>>(api, "/api/command", cwd),
        list::<Vec<wire::Named>>(api, "/api/skill", cwd)
    );
    let own = |name: &str, description: String, kind| Command {
        name: name.into(),
        description,
        argument_hint: String::new(),
        kind: Some(kind),
    };
    let short = "Compact the current session";
    let mut all: Vec<_> = COMPACT
        .map(|name| own(name, short.into(), CommandKind::Command))
        .into();
    for found in commands? {
        let description = found.description.unwrap_or_default();
        let command = own(&found.name, description, CommandKind::Command);
        match all.iter_mut().find(|known| known.name == command.name) {
            Some(known) => *known = command,
            None => all.push(command),
        }
    }
    for skill in skills? {
        if all.iter().all(|known| known.name != skill.id) {
            let description = skill.description.unwrap_or_default();
            all.push(own(&skill.id, description, CommandKind::Skill));
        }
    }
    Ok(all)
}

/// Paseo's own commands for making a conversation shorter.
pub const COMPACT: [&str; 2] = ["compact", "summarize"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_with_variants_starts_with_its_usual_one() {
        let model = |variants: Value| -> Model {
            let model = json!({
                "id": "m/1", "providerID": "p", "name": "M 1", "enabled": true,
                "capabilities": { "tools": true, "input": ["text", "image"], "output": [] },
                "variants": variants, "limit": { "context": 1000, "output": 10 },
            });
            describe(serde_json::from_value(model).unwrap())
        };
        let plain = model(json!([]));
        assert_eq!((plain.id.as_str(), plain.thinking.len()), ("p/m/1", 0));
        assert_eq!(plain.default_thinking, None);
        assert_eq!(plain.metadata["supportsAttachments"], true);
        let thinks = model(json!([{ "id": "high" }, { "id": "default" }]));
        let ids: Vec<_> = thinks.thinking.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["default", "high"]);
        assert_eq!(thinks.default_thinking.as_deref(), Some("default"));
    }

    #[test]
    fn a_models_name_has_two_parts() {
        let model = model_ref("p/m/1", Some("high")).unwrap();
        assert_eq!((model.provider.as_str(), model.id.as_str()), ("p", "m/1"));
        assert_eq!(model.name(), "p/m/1");
        assert_eq!(model_ref("p/m", Some(USUAL)).unwrap().variant, None);
        for wrong in ["m", "/m", "p/"] {
            assert!(model_ref(wrong, None).is_err(), "{wrong}");
        }
    }

    #[test]
    fn helpers_and_hidden_agents_are_no_modes() {
        let agent = |id: &str, mode: &str, hidden| wire::Agent {
            id: id.into(),
            name: id.into(),
            description: None,
            mode: mode.into(),
            hidden,
        };
        let agents = vec![
            agent("build", "primary", false),
            agent("own", "all", false),
            agent("title", "primary", true),
            agent("explore", "subagent", false),
        ];
        let modes: Vec<_> = choosable(agents).into_iter().map(|mode| mode.id).collect();
        assert_eq!(modes, ["build", "own"]);
    }
}
