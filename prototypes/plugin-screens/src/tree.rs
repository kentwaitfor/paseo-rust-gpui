//! What a plugin wants to show, as its renderer last said.

use std::collections::HashMap;

use gpui::SharedString;
use serde_json::{Map, Value};

use crate::style::{self, NodeStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub u32);

/// The events that the plugin listens to.
#[derive(Debug, Clone, Copy, Default)]
pub struct Events {
    pub press: bool,
    pub press_in: bool,
    pub press_out: bool,
    pub hover_in: bool,
    pub hover_out: bool,
}

#[derive(Debug, Default)]
pub struct Props {
    pub style: NodeStyle,
    pub events: Events,
    pub pressable: bool,
    pub disabled: bool,
    pub lines: Option<usize>,
    pub role: Option<gpui::Role>,
    pub label: Option<SharedString>,
}

#[derive(Debug)]
pub enum Kind {
    View(Props),
    Text(Props),
    Words(SharedString),
    /// Something that the prototype can't draw. It says so in its place.
    Missing(SharedString),
}

pub enum Change {
    Root(NodeId, String),
    /// Makes a node, or changes one that is there.
    Set(NodeId, Kind),
    Insert {
        parent: NodeId,
        child: NodeId,
        before: Option<NodeId>,
    },
    Remove {
        parent: NodeId,
        child: NodeId,
    },
    Clear(NodeId),
    Hide(NodeId, bool),
}

#[derive(Default)]
pub struct Node {
    pub kind: Option<Kind>,
    pub children: Vec<NodeId>,
    pub hidden: bool,
}

#[derive(Default)]
pub struct Tree {
    nodes: HashMap<NodeId, Node>,
    roots: HashMap<String, NodeId>,
}

impl Tree {
    pub fn root(&self, surface: &str) -> Option<NodeId> {
        self.roots.get(surface).copied()
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub fn apply(&mut self, change: Change) {
        match change {
            Change::Root(id, surface) => {
                self.nodes.insert(id, Node::default());
                self.roots.insert(surface, id);
            }
            Change::Set(id, kind) => self.nodes.entry(id).or_default().kind = Some(kind),
            Change::Insert {
                parent,
                child,
                before,
            } => {
                let children = &mut self.nodes.entry(parent).or_default().children;
                // React moves a node by inserting it again.
                children.retain(|id| *id != child);
                let at = before.and_then(|before| children.iter().position(|id| *id == before));
                children.insert(at.unwrap_or(children.len()), child);
            }
            Change::Remove { parent, child } => {
                if let Some(parent) = self.nodes.get_mut(&parent) {
                    parent.children.retain(|id| *id != child);
                }
                self.forget(child);
            }
            Change::Clear(id) => {
                let children = self
                    .nodes
                    .get_mut(&id)
                    .map(|node| std::mem::take(&mut node.children));
                for child in children.into_iter().flatten() {
                    self.forget(child);
                }
            }
            Change::Hide(id, hidden) => {
                if let Some(node) = self.nodes.get_mut(&id) {
                    node.hidden = hidden;
                }
            }
        }
    }

    fn forget(&mut self, id: NodeId) {
        if let Some(node) = self.nodes.remove(&id) {
            for child in node.children {
                self.forget(child);
            }
        }
    }
}

impl Change {
    /// Reads one commit. `unsupported` hears the name of whatever is left out.
    pub fn read(commit: &str, unsupported: &mut dyn FnMut(String)) -> Vec<Self> {
        let Ok(Value::Array(changes)) = serde_json::from_str(commit) else {
            unsupported("a commit that is not a list".into());
            return Vec::new();
        };
        changes
            .into_iter()
            .filter_map(|change| {
                let read = Self::read_one(&change, unsupported);
                if read.is_none() {
                    unsupported(format!("the change {change}"));
                }
                read
            })
            .collect()
    }

    fn read_one(change: &Value, unsupported: &mut dyn FnMut(String)) -> Option<Self> {
        let id = |at: usize| Some(NodeId(change.get(at)?.as_u64()?.try_into().ok()?));
        let text = |at: usize| change.get(at)?.as_str();
        Some(match text(0)? {
            "root" => Self::Root(id(1)?, text(2)?.into()),
            "set" => Self::Set(
                id(1)?,
                Kind::read(text(2)?, change.get(3)?.as_object()?, unsupported),
            ),
            "text" => Self::Set(id(1)?, Kind::Words(text(2)?.to_owned().into())),
            "insert" => Self::Insert {
                parent: id(1)?,
                child: id(2)?,
                before: id(3),
            },
            "remove" => Self::Remove {
                parent: id(1)?,
                child: id(2)?,
            },
            "clear" => Self::Clear(id(1)?),
            "hide" => Self::Hide(id(1)?, change.get(2)?.as_bool()?),
            _ => return None,
        })
    }
}

impl Kind {
    fn read(kind: &str, props: &Map<String, Value>, unsupported: &mut dyn FnMut(String)) -> Self {
        match kind {
            "View" => Self::View(Props::read(kind, props, unsupported)),
            "Text" => Self::Text(Props::read(kind, props, unsupported)),
            _ => {
                let name = props.get("name").and_then(Value::as_str).unwrap_or(kind);
                Self::Missing(name.to_owned().into())
            }
        }
    }
}

impl Props {
    fn read(kind: &str, from: &Map<String, Value>, unsupported: &mut dyn FnMut(String)) -> Self {
        let mut props = Self {
            style: NodeStyle::new(kind == "Text"),
            ..Self::default()
        };
        for (name, value) in from {
            let flag = value.as_bool().unwrap_or_default();
            match name.as_str() {
                "style" => {
                    if let Some(style) = value.as_object() {
                        style::read(style, &mut props.style, unsupported);
                    }
                }
                "events" => {
                    for event in value
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        match event {
                            "onPress" => props.events.press = true,
                            "onPressIn" => props.events.press_in = true,
                            "onPressOut" => props.events.press_out = true,
                            "onHoverIn" => props.events.hover_in = true,
                            "onHoverOut" => props.events.hover_out = true,
                            _ => unsupported(format!("{kind}: {event}")),
                        }
                    }
                }
                "pressable" => props.pressable = flag,
                "disabled" => props.disabled = flag,
                "numberOfLines" => {
                    props.lines = value
                        .as_u64()
                        .filter(|lines| *lines > 0)
                        .map(|lines| lines as usize)
                }
                "accessibilityLabel" | "aria-label" => {
                    props.label = value.as_str().map(|label| label.to_owned().into())
                }
                "accessibilityRole" | "role" => match value.as_str() {
                    Some("button") => props.role = Some(gpui::Role::Button),
                    Some("link") => props.role = Some(gpui::Role::Link),
                    _ => unsupported(format!("{kind}: {name} {value}")),
                },
                // It only names the element for tests.
                "testID" => {}
                _ => unsupported(format!("{kind}: {name}")),
            }
        }
        props
    }
}
