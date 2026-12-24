//! The tool servers and approved tools of one agent, in the words of the Agent SDK.

use std::fmt;

use paseo_core::agents::{Config, ToolRef, ToolServers};
use serde_json::{Map, Value, json};

use super::setup::Version;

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

/// Adds them to the options of the Agent SDK.
pub fn add<'a>(
    options: &mut Value,
    config: &'a Config,
    version: Option<Version>,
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
    let servers = config.tool_servers.as_ref();
    let servers = servers.filter(|servers| !servers.is_empty())?;
    if let Some(version) = version.filter(|version| *version < SINCE) {
        return Some(Skipped {
            names: servers.keys().map(String::as_str).collect(),
            version,
        });
    }
    options["mcpServers"] = in_sdk_form(servers).into();
    options["mcpServersDelivery"] = "initialize".into();
    None
}

fn in_sdk_form(servers: &ToolServers) -> Map<String, Value> {
    let servers = servers.iter().map(|(name, server)| {
        // Paseo's form is the SDK's own.
        let mut form = json!(server);
        if let Some(form) = form.as_object_mut()
            && form.get("alwaysLoad") == Some(&false.into())
        {
            form.remove("alwaysLoad");
        }
        (name.clone(), form)
    });
    servers.collect()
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
        assert_eq!(add(&mut options, &config, Some(SINCE)), None);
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
        let skipped = add(&mut options, &config, Some(Version(2, 1, 325)));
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
        assert_eq!(add(&mut options, &Config::default(), None), None);
        assert_eq!(options, json!({}));
    }
}
