//! What a provider offers to choose from.

use serde_json::{Map, Value};

use super::Mode;

/// What is known about a provider without asking it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct About {
    pub label: String,
    pub description: String,
    pub docs: Option<String>,
    /// The mode for agents that ask for none.
    pub default_mode: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    pub models: Vec<Model>,
    pub modes: Vec<Mode>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Model {
    pub id: String,
    /// Earlier names of the same model.
    pub aliases: Vec<String>,
    pub label: String,
    pub description: Option<String>,
    pub default: bool,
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

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Thinking {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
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
