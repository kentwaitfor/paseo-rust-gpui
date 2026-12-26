//! The tool servers and approved tools of one agent, in the words of the Agent SDK.

use std::fmt;

use paseo_core::agents::{Config, ToolRef, ToolServer};
use serde_json::{Map, Value, json};

use super::setup::Version;
use crate::adapters::equipped;

/// The first version that takes tool servers without having them on its command line, where other
/// programs could see their keys.
const SINCE: Version = Version(2, 1, 326);

/// Tool servers that Claude Code is too old for.
#[derive(Debug, PartialEq)]
pub struct Skipped<'a> {
    names: Vec<&'a str>,
    version: Version,
}

impl fmt::Display for Skipped<'_> {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<_> = self.names.iter().map(|name| format!("'{name}'")).collect();
        let (servers, them) = match self.names.len() {
            1 => ("server", "it"),
            _ => ("servers", "them"),
        };
        write!(
            to,
            "Skipped external MCP {servers} {} because Claude Code {} is older than {SINCE}. \
             Update Claude Code to {SINCE} or later to re-enable {them}.",
            names.join(", "),
            self.version
        )
    }
}

/// Adds them to the options of the Agent SDK. The helper offers the daemon's own tools inside its
/// process, which every version of Claude Code takes.
pub fn add<'a>(
    options: &mut Value,
    config: &'a Config,
    version: Option<Version>,
    has_own: bool,
) -> Option<Skipped<'a>> {
    if let Some(policy) = &config.tool_policy {
        let own = options["allowedTools"].as_array();
        let mut allowed = own.cloned().unwrap_or_default();
        for tool in &policy.preapproved {
            let tool = json!(match tool {
                ToolRef::Mcp { server, tool } => format!("mcp__{server}__{tool}"),
                ToolRef::Tool { name } => name.clone(),
            });
            if !allowed.contains(&tool) {
                allowed.push(tool);
            }
        }
        options["allowedTools"] = allowed.into();
    }
    let servers = config.tool_servers.iter().flatten();
    let (own, others): (Vec<_>, Vec<_>) =
        servers.partition(|(name, _)| has_own && *name == equipped::NAME);
    let old = version.filter(|version| *version < SINCE && !others.is_empty());
    let mut forms = Map::new();
    if old.is_none() && !others.is_empty() {
        forms.extend(
            others
                .iter()
                .map(|(name, server)| in_sdk_form(name, server)),
        );
        options["mcpServersDelivery"] = "initialize".into();
    }
    for (name, server) in own {
        let mut form = json!(server);
        form["type"] = "sdk".into();
        form["name"] = name.as_str().into();
        forms.insert(name.clone(), form);
    }
    if !forms.is_empty() {
        options["mcpServers"] = forms.into();
    }
    old.map(|version| Skipped {
        names: others.iter().map(|(name, _)| name.as_str()).collect(),
        version,
    })
}

/// Paseo's form is the SDK's own.
fn in_sdk_form(name: &str, server: &ToolServer) -> (String, Value) {
    let mut form = json!(server);
    if let Some(form) = form.as_object_mut()
        && form.get("alwaysLoad") == Some(&false.into())
    {
        form.remove("alwaysLoad");
    }
    (name.to_owned(), form)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agents_tools_are_in_what_claude_starts_with() {
        let config = Config {
            tool_servers: serde_json::from_value(json!({
                "docs": { "type": "http", "url": "https://docs.example", "alwaysLoad": false },
                "files": { "type": "stdio", "command": "files", "alwaysLoad": true },
            }))
            .unwrap(),
            tool_policy: serde_json::from_value(json!({ "preapproved": [
                { "kind": "mcp", "server": "docs", "tool": "read" },
                { "kind": "tool", "name": "Bash" },
            ] }))
            .unwrap(),
            ..Config::default()
        };
        let mut options = json!({ "allowedTools": ["Read", "Bash"] });
        assert_eq!(add(&mut options, &config, Some(SINCE), false), None);
        let expected = json!({
            "allowedTools": ["Read", "Bash", "mcp__docs__read"],
            "mcpServers": {
                "docs": { "type": "http", "url": "https://docs.example" },
                "files": { "type": "stdio", "command": "files", "alwaysLoad": true },
            },
            "mcpServersDelivery": "initialize",
        });
        assert_eq!(options, expected);

        let mut options = json!({});
        let skipped = add(&mut options, &config, Some(Version(2, 1, 325)), false);
        assert_eq!(
            skipped.unwrap().to_string(),
            "Skipped external MCP servers 'docs', 'files' because Claude Code 2.1.325 is older \
             than 2.1.326. Update Claude Code to 2.1.326 or later to re-enable them."
        );
        assert_eq!(options.get("mcpServers"), None);
    }

    #[test]
    fn an_agent_without_tools_of_its_own_changes_nothing() {
        let mut options = json!({});
        assert_eq!(add(&mut options, &Config::default(), None, false), None);
        assert_eq!(options, json!({}));
    }

    #[test]
    fn an_old_claude_gets_the_daemons_own_tools_too() {
        let config = Config {
            tool_servers: serde_json::from_value(json!({
                "docs": { "type": "http", "url": "https://docs.example" },
                "paseo": { "type": "http", "url": "http://127.0.0.1:1", "headers": { "A": "b" } },
            }))
            .unwrap(),
            ..Config::default()
        };
        let own = json!({
            "type": "sdk", "name": "paseo", "url": "http://127.0.0.1:1", "headers": { "A": "b" },
        });
        let mut options = json!({});
        let skipped = add(&mut options, &config, Some(Version(2, 1, 325)), true);
        assert_eq!(skipped.unwrap().names, ["docs"]);
        assert_eq!(options, json!({ "mcpServers": { "paseo": own } }));

        let mut options = json!({});
        assert_eq!(add(&mut options, &config, Some(SINCE), true), None);
        assert_eq!(options["mcpServers"]["paseo"], own);
        assert_eq!(options["mcpServers"]["docs"]["type"], "http");

        // The user has a server with the same name.
        let skipped = add(&mut json!({}), &config, Some(Version(2, 1, 325)), false);
        assert_eq!(skipped.unwrap().names, ["docs", "paseo"]);
    }
}
