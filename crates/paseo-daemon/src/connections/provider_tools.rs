//! Shows agents what they can make other agents with.

use paseo_core::agents::Config;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::tool_requests::{Tools, read};
use super::{describe_agent, provider_requests};
use crate::agent_tools::Outcome;
use crate::agent_tools::creation::split;
use crate::catalogs::{Entry, Offered};

#[derive(Deserialize)]
struct Wanted {
    provider: String,
    cwd: Option<String>,
    #[serde(default)]
    settings: Draft,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Draft {
    mode_id: Option<String>,
    model: Option<String>,
    thinking_option_id: Option<String>,
    features: Option<Map<String, Value>>,
}

impl Tools {
    pub(super) async fn providers(&self) -> Outcome {
        let entries = self.daemon.agents.catalogs().all(&None).await;
        let providers: Vec<_> = entries.iter().map(summary).collect();
        Ok(json!({ "providers": providers }))
    }

    /// The models that a new agent can choose.
    pub(super) async fn models(&self, arguments: Map<String, Value>) -> Outcome {
        let Wanted { provider, .. } = read(arguments)?;
        let folder = self.calling().await?.map(|caller| caller.cwd);
        let entry = self.entry(&folder, &provider);
        let catalog = match entry.await? {
            entry if entry.about.disabled => {
                return Err(format!("Provider '{provider}' is disabled"));
            }
            Entry { offered, .. } => match offered {
                Offered::Ready { catalog, .. } => catalog,
                Offered::Broken(error) => return Err(error),
                Offered::Missing | Offered::Loading => {
                    return Err(format!("Provider '{provider}' is not available"));
                }
            },
        };
        let models = catalog.models.iter().filter(|model| !model.retired);
        let models = models.map(|model| provider_requests::model(&provider, model.clone()));
        Ok(json!({ "provider": provider, "models": models.collect::<Vec<_>>() }))
    }

    pub(super) async fn inspect(&self, arguments: Map<String, Value>) -> Outcome {
        let Wanted {
            provider,
            cwd,
            settings,
        } = read(arguments)?;
        let (provider, model) = match split(&provider) {
            Some((provider, model)) => (provider, Some(model)),
            None => (&*provider, None),
        };
        let caller = self.calling().await?;
        let cwd = self.folder(cwd.as_deref(), caller.as_ref())?;
        let entry = self.entry(&Some(cwd.clone()), provider).await?;
        match &entry.offered {
            _ if entry.about.disabled => return Err(format!("Provider '{provider}' is disabled")),
            Offered::Ready { .. } => {}
            Offered::Broken(error) => return Err(error.clone()),
            Offered::Missing | Offered::Loading => {
                return Err(format!("Provider '{provider}' is unavailable"));
            }
        }
        let model = settings.model.or(model.map(str::to_owned));
        let config = Config {
            model: model.clone(),
            mode: settings.mode_id.filter(|mode| !mode.is_empty()),
            thinking: settings.thinking_option_id.filter(|id| !id.is_empty()),
            provider_options: settings.features,
            ..Config::default()
        };
        let agents = &self.daemon.agents;
        let settings = agents.settings_before(provider, cwd, config).await;
        let (settings, options) = settings.map_err(|error| error.to_string())?;
        let mut answer = summary(&entry);
        if let Some(answer) = answer.as_object_mut() {
            answer.remove("id");
            let features = describe_agent::features(&settings, &options);
            answer.insert("provider".into(), provider.into());
            answer.insert("selectedModel".into(), model.into());
            answer.insert("features".into(), json!(features));
        }
        Ok(answer)
    }

    async fn entry(&self, folder: &Option<String>, provider: &str) -> Result<Entry, String> {
        let entry = self.daemon.agents.catalogs().one(folder, provider).await;
        entry.ok_or_else(|| format!("Provider {provider} is not configured"))
    }
}

fn summary(entry: &Entry) -> Value {
    let (status, modes, error) = match &entry.offered {
        Offered::Loading => ("loading", None, None),
        Offered::Missing => ("unavailable", None, None),
        Offered::Broken(error) => ("error", None, Some(error)),
        Offered::Ready { catalog, .. } => ("available", Some(&catalog.modes), None),
    };
    let modes = modes.into_iter().flatten().map(describe_agent::mode);
    let mut summary = json!({
        "id": entry.provider,
        "label": entry.about.label,
        "description": entry.about.description,
        "enabled": !entry.about.disabled,
        "modes": modes.collect::<Vec<_>>(),
        "status": status,
    });
    if let Some(error) = error.filter(|error| !error.is_empty()) {
        summary["error"] = error.as_str().into();
    }
    summary
}
