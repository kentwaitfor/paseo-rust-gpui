//! What a provider offers to choose from.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::Mode;

/// What is known about a provider without asking it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct About {
    pub label: String,
    pub description: String,
    pub docs: Option<String>,
    /// An SVG picture, for providers that the apps have none of.
    pub icon: Option<String>,
    /// The mode for agents that ask for none.
    pub default_mode: Option<String>,
    /// The user added it in the settings.
    pub custom: bool,
    /// The user switched it off.
    pub disabled: bool,
    /// The models that the user wants to see first.
    pub shown_models: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    pub models: Vec<Model>,
    pub modes: Vec<Mode>,
}

impl Catalog {
    /// Adds the user's models, or changes the ones that are there already.
    pub fn add(&mut self, own: Vec<OwnModel>) {
        let usual = own.iter().filter(|own| own.default == Some(true));
        let usual: HashSet<String> = usual.map(|own| own.id.clone()).collect();
        for own in own {
            if let Some(known) = self.models.iter_mut().find(|known| known.id == own.id) {
                own.describe(known);
                continue;
            }
            self.models.push(own.into());
        }
        if !usual.is_empty() {
            let others = self.models.iter_mut();
            for model in others.filter(|model| !usual.contains(&model.id)) {
                model.default = Some(false);
            }
        }
    }

    /// Keeps only the first model of each name. Some programs list a model more than once.
    pub fn keep_first_of_each(&mut self) {
        let mut seen = HashSet::new();
        self.models.retain(|model| seen.insert(model.id.clone()));
    }
}

/// A model from the user's settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OwnModel {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub default: Option<bool>,
    pub thinking: Option<Vec<Thinking>>,
    pub default_thinking: Option<String>,
}

impl OwnModel {
    /// Changes what the user said something about.
    fn describe(self, model: &mut Model) {
        model.label = self.label;
        model.retired = false;
        model.description = self.description.or(model.description.take());
        model.default = self.default.or(model.default);
        if let Some(thinking) = self.thinking {
            model.thinking = thinking;
        }
        model.default_thinking = self.default_thinking.or(model.default_thinking.take());
    }
}

impl From<OwnModel> for Model {
    fn from(own: OwnModel) -> Self {
        let mut model = Self {
            id: own.id.clone(),
            ..Self::default()
        };
        own.describe(&mut model);
        model
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    /// Earlier names of the same model.
    pub aliases: Vec<String>,
    pub label: String,
    pub description: Option<String>,
    /// Whether agents that name no model get this one. `None` if nobody said anything about it.
    pub default: Option<bool>,
    /// Still works for agents that have it, but new ones cannot choose it.
    pub retired: bool,
    /// Replaced by a newer model, so lists show it further down.
    pub older: bool,
    /// How many tokens a conversation can hold.
    pub context_window: Option<u64>,
    /// How hard the model can think, if there is a choice.
    pub thinking: Vec<Thinking>,
    pub default_thinking: Option<String>,
    pub metadata: Map<String, Value>,
}

impl Model {
    pub fn is_default(&self) -> bool {
        self.default == Some(true)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Thinking {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    /// Whether the model starts with this level. `None` if nobody said anything about it, also
    /// where [`Model::default_thinking`] names the level.
    pub default: Option<bool>,
    pub metadata: Map<String, Value>,
}

/// A conversation that a provider has from before, not necessarily from Paseo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Earlier {
    pub id: String,
    pub cwd: String,
    pub title: Option<String>,
    /// The beginning of the user's first message.
    pub first_prompt: Option<String>,
    pub last_prompt: Option<String>,
    pub changed_at: String,
}

impl Earlier {
    /// Whether what a list shows of it contains the text, whatever the case.
    pub fn mentions(&self, text: &str) -> bool {
        let folder = self.cwd.rsplit(['/', '\\']).next().unwrap_or_default();
        let shown = [&self.title, &self.first_prompt, &self.last_prompt];
        let mut shown = shown.into_iter().flatten().map(String::as_str);
        let text = text.to_lowercase();
        let contains = |shown: &str| shown.to_lowercase().contains(&text);
        contains(folder) || shown.any(contains)
    }
}

/// Something a message can begin with, such as `/compact`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// Without the slash.
    pub name: String,
    pub description: String,
    /// What can follow the name.
    pub argument_hint: String,
    pub kind: Option<CommandKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    Command,
    /// Also works in the middle of a message.
    Skill,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_that_is_listed_twice_stays_once_with_the_users_words() {
        let model = |id: &str, label: &str| Model {
            id: id.into(),
            label: label.into(),
            ..Model::default()
        };
        let mut catalog = Catalog {
            models: vec![model("a", "A"), model("b", "B"), model("a", "Again")],
            modes: vec![],
        };
        catalog.add(vec![OwnModel {
            id: "a".into(),
            label: "Mine".into(),
            ..OwnModel::default()
        }]);
        catalog.keep_first_of_each();
        assert_eq!(catalog.models, [model("a", "Mine"), model("b", "B")]);
    }

    #[test]
    fn a_default_of_the_user_makes_all_other_models_not_the_default() {
        let own = |id: &str, default| OwnModel {
            id: id.into(),
            default,
            ..OwnModel::default()
        };
        let defaults = |added: Vec<OwnModel>| {
            let models = [("a", Some(true)), ("b", None)];
            let models = models.map(|(id, default)| own(id, default).into());
            let mut catalog = Catalog {
                models: models.into(),
                modes: vec![],
            };
            catalog.add(added);
            let models = catalog.models.iter();
            models.map(|model| model.default).collect::<Vec<_>>()
        };
        let (yes, no) = (Some(true), Some(false));
        assert_eq!(defaults(vec![own("c", None)]), [yes, None, None]);
        assert_eq!(defaults(vec![own("c", no)]), [yes, None, no]);
        assert_eq!(
            defaults(vec![own("c", yes), own("d", None)]),
            [no, no, yes, no]
        );
    }
}
