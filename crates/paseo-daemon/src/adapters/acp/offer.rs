//! What an agent lets the user choose: models, modes and how hard a model thinks. The agent tells
//! this in one of two forms, as lists of their own or as options with a category.

use paseo_core::agents::{Catalog, Mode, Model, Thinking};
use serde_json::{Map, Value};

pub const MODE: &str = "mode";
pub const MODEL: &str = "model";
pub const THINKING: &str = "thought_level";

/// The agent's last word on it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offer {
    options: Vec<Value>,
    modes: Value,
    models: Value,
}

/// One choice of an option, and the group it is in.
struct Choice<'a> {
    value: &'a str,
    about: &'a Value,
    group: Option<&'a str>,
}

impl Offer {
    /// `opened` is the answer to a new conversation, or to one that goes on.
    pub fn new(opened: &Value) -> Self {
        Self {
            options: list(&opened["configOptions"]).cloned().collect(),
            modes: opened["modes"].clone(),
            models: opened["models"].clone(),
        }
    }

    /// The agent always sends all options at once.
    pub fn update(&mut self, options: &Value) {
        self.options = list(options).cloned().collect();
    }

    /// The option that takes such a value. `value` matters only if there is more than one.
    pub fn option(&self, category: &str, value: Option<&str>) -> Option<&Value> {
        let fits = |option: &&Value| option["type"] == "select" && option["category"] == category;
        let all: Vec<_> = self.options.iter().filter(fits).collect();
        if category != THINKING || all.len() < 2 {
            return all.first().copied();
        }
        // Some models can switch thinking on and off, and have levels besides.
        let takes = |option: &&Value| value.is_none_or(|value| takes(option, value));
        let taking: Vec<_> = all.iter().copied().filter(takes).collect();
        let has_levels = |option: &&Value| {
            let mut values = choices(option).into_iter().map(|choice| choice.value);
            values.any(|value| value != "true" && value != "false")
        };
        let levels = taking.iter().copied().find(has_levels);
        levels.or(taking.first().copied()).or(all.first().copied())
    }

    /// What an option of this category is set to.
    pub fn current(&self, category: &str) -> Option<&str> {
        self.option(category, None)?["currentValue"].as_str()
    }

    /// What the option with this name is set to.
    pub fn value_of(&self, option: &str) -> Option<&str> {
        let is_it = |one: &&Value| one["type"] == "select" && one["id"] == option;
        self.options.iter().find(is_it)?["currentValue"].as_str()
    }

    pub fn takes(&self, category: &str, value: &str) -> bool {
        let option = self.option(category, Some(value));
        option.is_some_and(|option| takes(option, value))
    }

    /// Whether the agent has a list of modes besides its options.
    pub fn lists_modes(&self) -> bool {
        list(&self.modes["availableModes"]).next().is_some()
    }

    pub fn lists_model(&self, id: &str) -> bool {
        list(&self.models["availableModels"]).any(|model| model["modelId"] == id)
    }

    pub fn lists_models(&self) -> bool {
        list(&self.models["availableModels"]).next().is_some()
    }

    pub fn modes(&self) -> Vec<Mode> {
        let mode = |id: &str, about: &Value| Mode {
            id: id.into(),
            label: some(&about["name"]).unwrap_or_default(),
            description: some(&about["description"]),
            icon: None,
            color_tier: None,
            permission_tier: None,
            unattended: false,
        };
        if self.lists_modes() {
            let modes = list(&self.modes["availableModes"]);
            let modes = modes.filter_map(|about| Some(mode(about["id"].as_str()?, about)));
            return modes.collect();
        }
        let option = self.option(MODE, None);
        let choices = option.into_iter().flat_map(choices);
        choices.map(|one| mode(one.value, one.about)).collect()
    }

    /// The agent changed the mode.
    pub fn set_mode(&mut self, mode: &str) {
        let is_it = |option: &&mut Value| option["type"] == "select" && option["category"] == MODE;
        if let Some(option) = self.options.iter_mut().find(is_it) {
            option["currentValue"] = mode.into();
        }
        if self.modes.is_object() {
            self.modes["currentModeId"] = mode.into();
        }
    }

    /// The options that are neither the mode, the model nor how hard it thinks.
    pub fn others(&self) -> impl Iterator<Item = &Value> {
        let known = [MODE, MODEL].map(|category| self.option(category, None));
        let is_known = move |option: &Value| {
            let mut known = known.iter().flatten();
            option["category"] == THINKING || known.any(|known| std::ptr::eq(*known, option))
        };
        self.options.iter().filter(move |option| !is_known(option))
    }

    /// Where the option with this name is in the agent's list.
    pub fn position(&self, id: &str) -> Option<usize> {
        self.options.iter().position(|option| option["id"] == id)
    }

    /// What an option takes, each with its name for people.
    pub fn choices_of(option: &Value) -> Vec<(String, String)> {
        let choices = choices(option).into_iter();
        let choices = choices.map(|one| (one.value.into(), some(&one.about["name"])));
        choices
            .map(|(value, name)| (value, name.unwrap_or_default()))
            .collect()
    }

    /// How hard the model of the conversation can think, and how hard it does.
    pub fn model_levels(&self) -> (Vec<Thinking>, Option<String>) {
        let levels = self.levels();
        (levels.all, levels.usual)
    }

    /// The mode that the agent began with.
    pub fn first_mode(&self) -> Option<&str> {
        match self.lists_modes() {
            true => self.modes["currentModeId"].as_str(),
            false => self.current(MODE),
        }
    }

    /// The mode after the options changed. Options can also have modes of another kind than the
    /// agent's list, which do not count.
    pub fn mode_after(&self, before: Option<&str>) -> Option<String> {
        if !self.lists_modes() {
            return self.current(MODE).map(Into::into);
        }
        let known = |id: &&str| list(&self.modes["availableModes"]).any(|mode| mode["id"] == *id);
        let option = self.current(MODE).filter(known);
        let mode = option.or(before).or_else(|| self.first_mode());
        mode.map(Into::into)
    }

    /// The model that the agent began with.
    pub fn first_model(&self) -> Option<&str> {
        let listed = self.models["currentModelId"].as_str();
        listed.or_else(|| self.current(MODEL))
    }

    pub fn catalog(&self) -> Catalog {
        let session = self.levels();
        let models = if self.lists_models() {
            let current = &self.models["currentModelId"];
            let models = list(&self.models["availableModels"]);
            let models = models.filter_map(|about| {
                let id = about["modelId"].as_str()?;
                Some(model(id, about, about["modelId"] == *current, &session))
            });
            models.collect()
        } else {
            let option = self.option(MODEL, None);
            let current = option.map_or(&Value::Null, |option| &option["currentValue"]);
            let choices = option.into_iter().flat_map(choices);
            let models = choices.map(|one| {
                let mut model = model(one.value, one.about, *current == one.value, &session);
                model.metadata = one.metadata();
                model
            });
            models.collect()
        };
        Catalog {
            models,
            modes: self.modes(),
        }
    }

    /// How hard the model of the conversation can think.
    fn levels(&self) -> Levels {
        let Some(option) = self.option(THINKING, None) else {
            return Levels::default();
        };
        let choices = choices(option);
        let current = option["currentValue"].as_str();
        let usual = choices.iter().find(|one| Some(one.value) == current);
        Levels {
            usual: usual.map(|one| one.value.into()),
            all: choices.iter().map(|one| one.level(current)).collect(),
        }
    }
}

impl Choice<'_> {
    fn metadata(&self) -> Map<String, Value> {
        let group = self.group.map(|group| ("group".to_owned(), group.into()));
        group.into_iter().collect()
    }

    fn level(&self, current: Option<&str>) -> Thinking {
        Thinking {
            id: self.value.into(),
            label: some(&self.about["name"]).unwrap_or_default(),
            description: some(&self.about["description"]),
            default: Some(Some(self.value) == current),
            metadata: self.metadata(),
        }
    }
}

/// The names of what an option takes, for people.
pub fn names(option: &Value) -> String {
    let names = choices(option).into_iter().map(|choice| choice.value);
    names.collect::<Vec<_>>().join(", ")
}

fn takes(option: &Value, value: &str) -> bool {
    choices(option).iter().any(|choice| choice.value == value)
}

fn choices(option: &Value) -> Vec<Choice<'_>> {
    let mut all = vec![];
    for one in list(&option["options"]) {
        let (inside, group) = match one.get("value") {
            Some(_) => (std::slice::from_ref(one), None),
            None => {
                let inside = one["options"].as_array().map(Vec::as_slice);
                (inside.unwrap_or_default(), one["group"].as_str())
            }
        };
        all.extend(inside.iter().filter_map(|about| {
            let value = about["value"].as_str()?;
            Some(Choice {
                value,
                about,
                group,
            })
        }));
    }
    all
}

#[derive(Debug, Clone, Default)]
struct Levels {
    all: Vec<Thinking>,
    usual: Option<String>,
}

fn model(id: &str, about: &Value, is_default: bool, session: &Levels) -> Model {
    let levels = own_levels(&about["_meta"], is_default, session);
    let levels = levels.unwrap_or_else(|| session.clone());
    Model {
        id: id.into(),
        label: some(&about["name"]).unwrap_or_default(),
        description: some(&about["description"]),
        default: Some(is_default),
        thinking: levels.all,
        default_thinking: levels.usual,
        ..Model::default()
    }
}

/// The levels that some agents name for each model. `None` leaves those of the conversation, which
/// are about the model that it began with.
fn own_levels(about: &Value, is_default: bool, session: &Levels) -> Option<Levels> {
    let about = about.as_object()?;
    let filled = |value: &Value| some(value).filter(|text| !text.is_empty());
    let has = |name: &str| about.get(name);
    let can = has("supportsReasoningEffort").map_or(Some(None), |can| can.as_bool().map(Some))?;
    let current = match has("reasoningEffort") {
        None | Some(Value::Null) => None,
        Some(level) => Some(filled(level)?),
    };
    let mut marked = None;
    let efforts = match has("reasoningEfforts") {
        None => None,
        Some(efforts) => {
            let mut all = vec![];
            for effort in efforts.as_array()? {
                let id = filled(&effort["id"])?;
                let id = match effort.get("value") {
                    None => id,
                    Some(value) => filled(value)?,
                };
                let description = match effort.get("description") {
                    None | Some(Value::Null) => None,
                    Some(text) => Some(some(text)?),
                };
                let default = effort.get("default").map_or(Some(false), Value::as_bool)?;
                if default && marked.is_none() {
                    marked = Some(id.clone());
                }
                all.push(Thinking {
                    id,
                    label: some(&effort["label"])?,
                    description,
                    ..Thinking::default()
                });
            }
            Some(all)
        }
    };
    let plain = match has("thinking_levels") {
        None => None,
        Some(levels) => {
            let level = |level: &Value| {
                let id = filled(level)?;
                let mut letters = id.chars();
                let first = letters.next()?.to_uppercase();
                Some(Thinking {
                    label: first.chain(letters).collect(),
                    id,
                    ..Thinking::default()
                })
            };
            Some(
                levels
                    .as_array()?
                    .iter()
                    .map(level)
                    .collect::<Option<Vec<_>>>()?,
            )
        }
    };
    let only_names = efforts.is_none();
    let all = efforts.or(plain);
    if can == Some(false) || all.as_ref().is_some_and(Vec::is_empty) {
        return Some(Levels::default());
    }
    let mut all = all?;
    let has = |id: &String| all.iter().any(|level| level.id == *id);
    let twice = |(at, level): (usize, &Thinking)| all[..at].iter().any(|one| one.id == level.id);
    if all.iter().enumerate().any(twice) {
        return None;
    }
    let session = session.usual.clone();
    let usual = session.clone().filter(|_| is_default).filter(has);
    let usual = usual.or(current.filter(has)).or(marked);
    let usual = usual.or_else(|| session.filter(|_| only_names).filter(has));
    for level in &mut all {
        level.default = Some(Some(&level.id) == usual.as_ref());
    }
    Some(Levels { all, usual })
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn some(text: &Value) -> Option<String> {
    text.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn select(category: &str, current: &str, values: &[&str]) -> Value {
        let choice = |value: &&str| json!({ "value": value, "name": value.to_uppercase() });
        json!({
            "id": format!("{category}-id"), "type": "select", "category": category,
            "currentValue": current, "options": values.iter().map(choice).collect::<Vec<_>>(),
        })
    }

    fn ids(levels: &[Thinking]) -> Vec<&str> {
        levels.iter().map(|level| &*level.id).collect()
    }

    #[test]
    fn options_stand_in_for_the_lists_that_an_agent_does_not_have() {
        let mut model = select(MODEL, "b", &["a"]);
        let grouped = json!({ "group": "G", "options": [{ "value": "b", "name": "B" }] });
        model["options"].as_array_mut().unwrap().push(grouped);
        let offer = Offer::new(&json!({
            "configOptions": [model, select(MODE, "ask", &["ask", "plan"]),
                select(THINKING, "low", &["low", "high"])],
        }));
        let catalog = offer.catalog();
        let models: Vec<_> = catalog.models.iter().map(|m| (&*m.id, m.default)).collect();
        assert_eq!(models, [("a", Some(false)), ("b", Some(true))]);
        assert_eq!(catalog.models[1].metadata["group"], "G");
        assert_eq!(ids(&catalog.models[0].thinking), ["low", "high"]);
        assert_eq!(catalog.models[0].default_thinking.as_deref(), Some("low"));
        assert_eq!(catalog.modes[1].label, "PLAN");
        assert_eq!(
            (offer.first_mode(), offer.first_model()),
            (Some("ask"), Some("b"))
        );
        assert!(offer.takes(MODEL, "b") && !offer.takes(MODEL, "c"));
    }

    #[test]
    fn a_model_can_have_levels_of_its_own() {
        let models = json!({ "currentModelId": "a", "availableModels": [
            { "modelId": "a", "name": "A", "_meta": { "reasoningEfforts": [
                { "id": "1", "value": "low", "label": "Low", "default": true },
                { "id": "2", "value": "max", "label": "Max" },
            ] } },
            { "modelId": "b", "name": "B", "_meta": { "supportsReasoningEffort": false } },
            { "modelId": "c", "name": "C", "_meta": { "thinking_levels": ["off", "max"] } },
            { "modelId": "d", "name": "D", "_meta": { "reasoningEfforts": "?" } },
        ] });
        let options = json!([select(THINKING, "max", &["high", "max"])]);
        let offer = Offer::new(&json!({ "models": models, "configOptions": options }));
        let models = offer.catalog().models;
        let level = |at: usize| {
            let model: &Model = &models[at];
            (ids(&model.thinking), model.default_thinking.as_deref())
        };
        assert_eq!(level(0), (vec!["low", "max"], Some("max")));
        assert_eq!(level(1), (vec![], None));
        assert_eq!(level(2), (vec!["off", "max"], Some("max")));
        assert_eq!(models[2].thinking[0].label, "Off");
        assert_eq!(level(3), (vec!["high", "max"], Some("max")));
    }

    #[test]
    fn a_switch_for_thinking_does_not_hide_the_levels() {
        let options = json!([
            select(THINKING, "true", &["true", "false"]),
            select(THINKING, "low", &["low"]),
        ]);
        let offer = Offer::new(&json!({ "configOptions": options }));
        assert_eq!(offer.current(THINKING), Some("low"));
        let switch = offer.option(THINKING, Some("false")).unwrap();
        assert_eq!(names(switch), "true, false");
    }

    #[test]
    fn the_agents_list_of_modes_counts_more_than_its_options() {
        let modes = json!({ "currentModeId": "ask", "availableModes": [
            { "id": "ask", "name": "Ask" }, { "id": "plan", "name": "Plan" },
        ] });
        let mut offer = Offer::new(&json!({ "modes": modes }));
        assert_eq!(offer.first_mode(), Some("ask"));
        offer.update(&json!([select(MODE, "other", &["other"])]));
        assert_eq!(offer.mode_after(Some("plan")).as_deref(), Some("plan"));
        offer.update(&json!([select(MODE, "ask", &["ask"])]));
        assert_eq!(offer.mode_after(Some("plan")).as_deref(), Some("ask"));
        assert_eq!(offer.modes().len(), 2);
    }
}
