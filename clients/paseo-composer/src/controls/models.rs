//! Which model an agent has, and how much it thinks.

use paseo_protocol::{
    AgentSnapshotPayload, ProviderSnapshotEntry, ProviderSnapshotEntryModelsItem,
    ProviderSnapshotEntryStatus,
};

use super::labels::thinking_label;

pub type Model = ProviderSnapshotEntryModelsItem;

/// How much a model thinks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Level {
    pub id: String,
    pub label: String,
}

/// What an agent says of itself.
#[derive(Debug, Clone, Copy, Default)]
pub struct Runs<'a> {
    /// What it works with right now.
    pub model: Option<&'a str>,
    pub thinking: Option<&'a str>,
    /// What the user chose.
    pub chosen_model: Option<&'a str>,
    pub chosen_thinking: Option<&'a str>,
}

impl<'a> Runs<'a> {
    pub fn of(agent: &'a AgentSnapshotPayload) -> Self {
        let now = agent.runtime_info.as_ref();
        Self {
            model: now.and_then(|now| now.model.as_ref()?.as_deref()),
            thinking: now.and_then(|now| now.thinking_option_id.as_ref()?.as_deref()),
            chosen_model: agent.model.as_deref(),
            chosen_thinking: agent.thinking_option_id.as_ref().and_then(Option::as_deref),
        }
    }
}

/// What to show of the model of an agent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chosen {
    /// The model may be one that its provider does not list.
    pub model: Option<String>,
    pub levels: Vec<Level>,
    pub level: Option<String>,
}

fn text(id: Option<&str>) -> Option<&str> {
    id.map(str::trim).filter(|id| !id.is_empty())
}

/// Finds a model by its ID or by another name of it.
pub(crate) fn by_name<'a>(models: &[&'a Model], id: Option<&str>) -> Option<&'a Model> {
    let id = id?;
    let by_id = models.iter().find(|model| model.id == id);
    let is_alias = |model: &&&Model| model.aliases.iter().flatten().any(|alias| alias == id);
    by_id.or_else(|| models.iter().find(is_alias)).copied()
}

/// The models that the user can choose.
pub(crate) fn selectable(provider: &ProviderSnapshotEntry) -> Vec<&Model> {
    let models = provider.models.iter().flatten();
    models
        .filter(|model| model.is_selectable != Some(false))
        .collect()
}

pub(crate) fn usual<'a>(models: &[&'a Model]) -> Option<&'a Model> {
    let usual = models.iter().find(|model| model.is_default == Some(true));
    usual.or_else(|| models.first()).copied()
}

impl Chosen {
    /// `provider` is `None` while it is not known.
    pub fn of(provider: Option<&ProviderSnapshotEntry>, runs: Runs<'_>) -> Self {
        Self::among(&provider.map(selectable).unwrap_or_default(), runs)
    }

    pub(super) fn among(models: &[&Model], runs: Runs<'_>) -> Self {
        let running = text(runs.model);
        // What runs may have a name that the provider does not list. Then the user's choice says more.
        let listed = by_name(models, running).map(|model| &*model.id);
        let wanted = listed.or(text(runs.chosen_model)).or(running);
        let model = match wanted {
            Some(wanted) => by_name(models, Some(wanted)),
            None => usual(models),
        };
        let id = model.map(|model| &*model.id).or(wanted);
        let levels = levels(model, runs);
        Self {
            model: id.map(Into::into),
            level: levels.0,
            levels: levels.1,
        }
    }

    /// This model and this level, whatever else there is. Empty if none is chosen.
    pub(crate) fn exactly(
        provider: Option<&ProviderSnapshotEntry>,
        model: &str,
        level: &str,
    ) -> Self {
        let models = provider.map(selectable).unwrap_or_default();
        let levels = listed_levels(by_name(&models, text(Some(model))));
        let first = levels.first().map(|level| level.id.clone());
        Self {
            model: text(Some(model)).map(Into::into),
            level: text(Some(level)).map(Into::into).or(first),
            levels,
        }
    }

    /// The name of the level, if there are any.
    pub fn level_name(&self) -> Option<&str> {
        let chosen = self
            .levels
            .iter()
            .find(|level| Some(&level.id) == self.level.as_ref());
        Some(&chosen.or_else(|| self.levels.first())?.label)
    }
}

fn listed_levels(model: Option<&Model>) -> Vec<Level> {
    let listed = model.and_then(|model| model.thinking_options.as_ref());
    let listed = listed.into_iter().flatten().map(|level| Level {
        id: level.id.clone(),
        label: thinking_label(&level.id, Some(&level.label)),
    });
    listed.collect()
}

/// The level, and all that there are.
fn levels(model: Option<&Model>, runs: Runs<'_>) -> (Option<String>, Vec<Level>) {
    let mut all = listed_levels(model);
    let has = |id: &str| all.iter().any(|level| level.id == id);
    let level = runs
        .thinking
        .filter(|id| has(id))
        .or(runs
            .chosen_thinking
            .filter(|id| !id.is_empty() && *id != "default"))
        .or(model.and_then(|model| model.default_thinking_option_id.as_deref()));
    // The agent works at its level even if the model does not list it.
    if let Some(level) = level.filter(|level| !all.is_empty() && !has(level)) {
        all.push(Level {
            id: level.into(),
            label: thinking_label(level, None),
        });
    }
    let level = level.or(all.first().map(|level| &*level.id));
    (level.map(Into::into), all)
}

/// Also those that the user can't choose.
pub(super) fn all(provider: &ProviderSnapshotEntry) -> Vec<&Model> {
    provider.models.iter().flatten().collect()
}

/// The ID if the model is not among them.
pub(super) fn label_of(models: &[&Model], id: &str) -> String {
    let listed = models.iter().find(|model| model.id == id);
    listed.map_or(id, |model| &model.label).into()
}

/// What the button of the model says. `provider` is `None` if it is not among those that are known.
pub fn model_name(
    provider: Option<&ProviderSnapshotEntry>,
    model: Option<&str>,
    is_loading: bool,
) -> String {
    const LOADING: &str = "Loading...";
    let Some(provider) = provider else {
        let text = if is_loading { LOADING } else { "Select model" };
        return text.into();
    };
    if provider.models.as_ref().is_none_or(Vec::is_empty) {
        match provider.status {
            ProviderSnapshotEntryStatus::Loading => return LOADING.into(),
            ProviderSnapshotEntryStatus::Ready if provider.models.is_none() => {
                return LOADING.into();
            }
            ProviderSnapshotEntryStatus::Ready => {}
            ProviderSnapshotEntryStatus::Error | ProviderSnapshotEntryStatus::Unavailable => {
                return "Error".into();
            }
        }
    }
    let models = selectable(provider);
    let model = text(model);
    let listed = models.iter().find(|one| Some(&*one.id) == model);
    match (listed, model) {
        (Some(listed), _) => listed.label.clone(),
        (None, Some(model)) => model.into(),
        (None, None) => usual(&models).map_or("Default".into(), |model| model.label.clone()),
    }
}

/// These are Paseo's own cases.
#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn provider(models: &Value) -> ProviderSnapshotEntry {
        let entry = json!({ "provider": "codex", "status": "ready", "models": models });
        serde_json::from_value(entry).unwrap()
    }

    fn model(id: &str, levels: &[&str], usual: Option<&str>) -> Value {
        let level = |id: &&str| json!({ "id": id, "label": id });
        let levels: Vec<_> = levels.iter().map(level).collect();
        let mut model = json!({
            "provider": "codex",
            "id": id,
            "label": format!("Model {id}"),
            "thinkingOptions": levels,
        });
        if let Some(usual) = usual {
            model["defaultThinkingOptionId"] = usual.into();
        }
        model
    }

    /// The model, the level and its name.
    fn chosen(models: &[Value], runs: Runs<'_>) -> [String; 3] {
        let provider = provider(&json!(models));
        let chosen = Chosen::of(Some(&provider), runs);
        let name = chosen.level_name().unwrap_or_default().to_owned();
        [
            chosen.model.unwrap_or_default(),
            chosen.level.unwrap_or_default(),
            name,
        ]
    }

    #[test]
    fn another_name_of_a_model_counts() {
        let mut fable = model("fable", &["high"], Some("high"));
        fable["aliases"] = json!(["fable[1m]"]);
        let runs = Runs {
            chosen_model: Some("fable[1m]"),
            ..Runs::default()
        };
        assert_eq!(chosen(&[fable], runs), ["fable", "high", "High"]);
    }

    #[test]
    fn what_runs_counts_before_what_was_chosen() {
        let models = [model("a", &["low", "medium", "high"], Some("low"))];
        let runs = Runs {
            model: Some("a"),
            chosen_model: Some("b"),
            ..Runs::default()
        };
        assert_eq!(chosen(&models, runs), ["a", "low", "Low"]);
        let high = Runs {
            chosen_thinking: Some("high"),
            ..runs
        };
        assert_eq!(chosen(&models, high), ["a", "high", "High"]);
        let runs_high = Runs {
            thinking: Some("high"),
            chosen_thinking: Some("medium"),
            ..runs
        };
        assert_eq!(chosen(&models, runs_high), ["a", "high", "High"]);
        // The model does not list this one.
        let runs_max = Runs {
            thinking: Some("max"),
            ..high
        };
        assert_eq!(chosen(&models, runs_max), ["a", "high", "High"]);
    }

    #[test]
    fn a_level_that_is_not_listed_joins_the_others() {
        let provider = provider(&json!([model("a", &["low", "max"], Some("low"))]));
        let runs = Runs {
            model: Some("a"),
            chosen_thinking: Some("xhigh"),
            ..Runs::default()
        };
        let chosen = Chosen::of(Some(&provider), runs);
        let ids: Vec<_> = chosen.levels.iter().map(|level| &*level.id).collect();
        assert_eq!(ids, ["low", "max", "xhigh"]);
        assert_eq!(chosen.level_name(), Some("Extra high"));
    }

    #[test]
    fn a_model_that_is_not_listed_shows_all_the_same() {
        let models = [model("default", &["low", "medium"], None)];
        let runs = Runs {
            model: Some("long-name-of-the-default"),
            chosen_model: Some("default"),
            ..Runs::default()
        };
        assert_eq!(chosen(&models, runs), ["default", "low", "Low"]);
        let new = Runs {
            model: Some("new"),
            chosen_model: Some(" new "),
            chosen_thinking: Some("max"),
            ..Runs::default()
        };
        assert_eq!(chosen(&models, new), ["new", "max", ""]);
    }

    #[test]
    fn without_any_choice_it_is_the_usual_one() {
        let mut second = model("b", &["low"], Some("low"));
        second["isDefault"] = true.into();
        let models = [model("a", &[], None), second];
        assert_eq!(chosen(&models, Runs::default()), ["b", "low", "Low"]);
        assert_eq!(chosen(&models[..1], Runs::default()), ["a", "", ""]);
    }

    #[test]
    fn the_button_says_what_the_provider_is_doing() {
        let name = |entry: Value, model| {
            let entry = serde_json::from_value(entry).unwrap();
            model_name(Some(&entry), model, false)
        };
        let bare = |status| json!({ "provider": "codex", "status": status });
        assert_eq!(model_name(None, Some("a"), true), "Loading...");
        assert_eq!(model_name(None, Some("a"), false), "Select model");
        assert_eq!(name(bare("loading"), Some("a")), "Loading...");
        assert_eq!(name(bare("unavailable"), Some("a")), "Error");
        let mut entry = bare("ready");
        entry["models"] = json!([]);
        assert_eq!(name(entry.clone(), None), "Default");
        assert_eq!(name(entry.clone(), Some("a")), "a");
        entry["models"] = json!([model("a", &[], None)]);
        assert_eq!(name(entry.clone(), Some("a")), "Model a");
        assert_eq!(name(entry.clone(), Some("b")), "b");
        // It still shows the models that it had.
        entry["status"] = "error".into();
        assert_eq!(name(entry, None), "Model a");
    }
}
