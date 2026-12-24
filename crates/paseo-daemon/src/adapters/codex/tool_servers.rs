//! An agent's own tool servers, in the words of Codex's settings.

use paseo_core::agents::{ToolPolicy, ToolServer, ToolServers};
use serde_json::{Map, Value, json};

/// Adds them to the settings of a conversation. Codex also hears which of their tools are approved,
/// because in some modes it refuses such a call without asking.
pub fn add(settings: &mut Map<String, Value>, servers: &ToolServers, policy: Option<&ToolPolicy>) {
    // Named one by one, they leave those that the user set for Codex itself. Codex splits such a
    // name at its dots, so a server with a dot in its name needs the whole table.
    let whole = servers.keys().any(|name| name.contains('.'));
    let servers = servers.iter().map(|(name, server)| {
        let mut written = written(server);
        let approved = policy.into_iter().flat_map(ToolPolicy::approved_on_servers);
        for (_, tool) in approved.filter(|(server, _)| server == name) {
            written["tools"][tool] = json!({ "approval_mode": "approve" });
        }
        (name, written)
    });
    if whole {
        let servers = servers.map(|(name, server)| (name.clone(), server));
        settings.insert("mcp_servers".into(), servers.collect());
    } else {
        settings.extend(servers.map(|(name, server)| (format!("mcp_servers.{name}"), server)));
    }
}

fn written(server: &ToolServer) -> Value {
    let mut written = match server {
        ToolServer::Stdio {
            command, args, env, ..
        } => json!({ "command": command, "args": args, "env": env }),
        ToolServer::Http(remote) | ToolServer::Sse(remote) => {
            json!({ "url": remote.url, "http_headers": remote.headers })
        }
    };
    if let Some(fields) = written.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn added(servers: Value) -> Value {
        with_policy(servers, None)
    }

    fn with_policy(servers: Value, policy: Option<&ToolPolicy>) -> Value {
        let mut settings = Map::from_iter([("web_search".into(), json!("live"))]);
        add(
            &mut settings,
            &serde_json::from_value(servers).unwrap(),
            policy,
        );
        settings.into()
    }

    #[test]
    fn each_server_is_a_setting_of_its_own() {
        let seen = added(json!({
            "hub": { "type": "http", "url": "https://hub.example", "headers": { "A": "b" } },
            "old": { "type": "sse", "url": "https://old.example", "alwaysLoad": true },
            "own": { "type": "stdio", "command": "run", "args": ["-x"] },
        }));
        let expected = json!({
            "web_search": "live",
            "mcp_servers.hub": { "url": "https://hub.example", "http_headers": { "A": "b" } },
            "mcp_servers.old": { "url": "https://old.example" },
            "mcp_servers.own": { "command": "run", "args": ["-x"] },
        });
        assert_eq!(seen, expected);
        assert_eq!(added(json!({})), json!({ "web_search": "live" }));
    }

    #[test]
    fn approved_tools_are_named_with_their_server() {
        let policy = json!({ "unmatched": "deny", "preapproved": [
            { "kind": "mcp", "server": "hub", "tool": "read" },
            { "kind": "mcp", "server": "paseo", "tool": "speak" },
            { "kind": "tool", "name": "bash" },
        ] });
        let policy = serde_json::from_value(policy).unwrap();
        let server = json!({ "type": "stdio", "command": "run" });
        let seen = with_policy(json!({ "hub": server, "other": server }), Some(&policy));
        let expected = json!({
            "web_search": "live",
            "mcp_servers.hub": {
                "command": "run", "tools": { "read": { "approval_mode": "approve" } },
            },
            "mcp_servers.other": { "command": "run" },
        });
        assert_eq!(seen, expected);
    }

    #[test]
    fn a_dot_in_a_name_needs_the_whole_table() {
        let server = json!({ "type": "stdio", "command": "run" });
        let seen = added(json!({ "a.b": server, "c": server }));
        let servers = json!({ "a.b": { "command": "run" }, "c": { "command": "run" } });
        assert_eq!(
            seen,
            json!({ "web_search": "live", "mcp_servers": servers })
        );
    }
}
