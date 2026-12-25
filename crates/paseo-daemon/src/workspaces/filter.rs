//! Which workspaces a client wants to see.

use std::path::Path;

use paseo_core::search::{Closeness, Search};
use paseo_core::workspaces::Project;
use serde_json::{Map, Value};

use super::Entry;

/// The workspaces that a client wants to see.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub project: Option<String>,
    pub prefix: String,
    pub background: bool,
    /// Only what works in this folder, as an absolute path.
    pub within: Option<String>,
    pub query: Option<Query>,
    /// For clients that do not know workspaces without one.
    pub needs_project: bool,
}

/// What a client looks for in the names of workspaces.
#[derive(Debug, Clone)]
pub struct Query {
    pub text: String,
    pub search: Search,
}

impl Query {
    /// `None` if there is nothing to look for.
    pub fn new(text: &str) -> Option<Self> {
        Some(Self {
            text: text.trim().to_owned(),
            search: Search::new(text)?,
        })
    }
}

impl Filter {
    pub fn fits(&self, entry: &Entry) -> bool {
        self.closeness(entry).is_some()
    }

    /// How well a workspace fits, or `None` if the client does not want it.
    pub fn closeness(&self, entry: &Entry) -> Option<Closeness> {
        let workspace = &entry.workspace;
        let id = &workspace.workspace_id;
        // A client that names a hidden workspace wants to see it.
        let named = self.query.as_ref().is_some_and(|query| query.text == *id);
        let project = &self.project;
        let within = |folder: &String| Path::new(&workspace.cwd).starts_with(folder);
        let wanted = (self.background || !workspace.background || named)
            && id.starts_with(&self.prefix)
            && (workspace.project_id.is_some() || !self.needs_project)
            && (project.is_none() || workspace.project_id == *project)
            && self.within.as_ref().is_none_or(within);
        if !wanted {
            return None;
        }
        let Some(query) = &self.query else {
            return Some(Closeness::Word);
        };
        let git = entry.git.as_ref().and_then(|git| git.branch.as_deref());
        let project = entry.project.as_ref().map(Project::name);
        let labels = workspace.extra.get("labels").and_then(Value::as_array);
        let mut names = vec![
            workspace.name(),
            git.or(workspace.branch.as_deref()).unwrap_or_default(),
            project.unwrap_or_default(),
            workspace.project_id.as_deref().unwrap_or_default(),
            &workspace.cwd,
            id,
        ];
        names.extend(labels.into_iter().flatten().filter_map(Value::as_str));
        let facts = facts(&workspace.metadata);
        names.extend(facts.iter().map(String::as_str));
        query.search.closeness(&names)
    }
}

/// The first values of the notes that others keep on a workspace, issues before all else.
fn facts(notes: &Map<String, Value>) -> Vec<String> {
    const MOST: usize = 64;
    fn collect(value: &Value, depth: u8, facts: &mut Vec<String>) {
        if facts.len() >= MOST {
            return;
        }
        match value {
            Value::Null => {}
            Value::Array(values) if depth < 2 => {
                values.iter().for_each(|one| collect(one, depth + 1, facts));
            }
            Value::Object(values) if depth < 2 => {
                values
                    .values()
                    .for_each(|one| collect(one, depth + 1, facts));
            }
            Value::Array(_) | Value::Object(_) => {}
            Value::String(text) if text.trim().is_empty() => {}
            Value::String(text) => facts.push(text.trim().to_owned()),
            Value::Number(_) | Value::Bool(_) => facts.push(value.to_string()),
        }
    }
    let mut facts = vec![];
    let others = notes.iter().filter(|(name, _)| *name != "issues");
    let ordered = notes.get("issues").into_iter();
    for value in ordered.chain(others.map(|(_, value)| value)) {
        collect(value, 0, &mut facts);
    }
    facts
}
