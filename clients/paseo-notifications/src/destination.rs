//! What a click on a notice opens.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::text::trimmed;

#[derive(Debug, Clone, PartialEq)]
pub enum Destination {
    /// Its tab stays when the person goes on to another one.
    Agent {
        host: String,
        agent: String,
    },
    Terminal {
        host: String,
        workspace: String,
        terminal: String,
    },
    Plugin(Box<PluginDestination>),
    /// The first screen of this daemon.
    Host {
        host: String,
    },
}

/// The plugin decides what opens. Without the plugin it is `opens`, or else the first screen of the daemon.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginDestination {
    pub host: String,
    pub plugin: String,
    pub notice: String,
    pub opens: Option<PluginOpens>,
    /// For the plugin itself.
    pub data: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginOpens {
    Agent(String),
    Workspace(String),
    Screen {
        id: String,
        params: Option<BTreeMap<String, String>>,
    },
}

impl Destination {
    /// Reads what a notice carries. `None` if it names no daemon.
    pub fn read(carried: &Value) -> Option<Self> {
        let host = id(carried, "serverId")?;
        if id(carried, "kind").as_deref() == Some("plugin") {
            return Some(Self::Plugin(Box::new(PluginDestination {
                host,
                plugin: id(carried, "pluginId")?,
                notice: id(carried, "notificationId")?,
                opens: PluginOpens::read(&carried["open"]),
                data: carried["data"].as_object().cloned(),
            })));
        }
        if let (Some(workspace), Some(terminal)) =
            (id(carried, "workspaceId"), id(carried, "terminalId"))
        {
            return Some(Self::Terminal {
                host,
                workspace,
                terminal,
            });
        }
        Some(match id(carried, "agentId") {
            Some(agent) => Self::Agent { host, agent },
            None => Self::Host { host },
        })
    }
}

impl PluginOpens {
    fn read(said: &Value) -> Option<Self> {
        match &*id(said, "type")? {
            "agent" => id(said, "agentId").map(Self::Agent),
            "workspace" => id(said, "workspaceId").map(Self::Workspace),
            "screen" => Some(Self::Screen {
                id: id(said, "screenId")?,
                params: match said.get("params") {
                    None => None,
                    Some(params) => Some(texts(params)?),
                },
            }),
            _ => None,
        }
    }
}

fn id(carried: &Value, name: &str) -> Option<String> {
    trimmed(carried.get(name)?.as_str()?).map(str::to_owned)
}

/// `None` if one of them has no name or is no text.
fn texts(params: &Value) -> Option<BTreeMap<String, String>> {
    let read = |(name, text): (&String, &Value)| {
        trimmed(name)?;
        Some((name.clone(), text.as_str()?.to_owned()))
    };
    params.as_object()?.iter().map(read).collect()
}
