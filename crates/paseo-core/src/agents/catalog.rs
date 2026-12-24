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
    /// How hard the model can think, if there is a choice.
    pub thinking: Vec<Thinking>,
    pub default_thinking: Option<String>,
    pub metadata: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Thinking {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}
