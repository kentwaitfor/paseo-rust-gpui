//! Which of the tools the user leaves on.

use serde_json::{Map, Value};

/// What the settings say about one caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    on: bool,
    without: Vec<String>,
}

/// The switches for all agents. They are on unless the user turned them off.
#[derive(Debug, Clone, Copy)]
pub struct Switches {
    /// Whether agents get the tools.
    pub are_on: bool,
    /// The tools that work on other agents, which are all there are.
    pub of_agents: bool,
    /// Whether the tools can be reached.
    pub are_served: bool,
}

impl Switches {
    pub fn read(settings: &Map<String, Value>) -> Self {
        let is = |path: &str| find(settings, path).and_then(Value::as_bool);
        let are_served = is("mcp/enabled") != Some(false);
        let older = are_served && is("mcp/injectIntoAgents") != Some(false);
        Self {
            are_on: is("tools/enabled").unwrap_or(older),
            of_agents: is("tools/groups/orchestration") != Some(false),
            are_served,
        }
    }
}

impl Rules {
    /// For an agent of this provider. `None` is the user, who has the tools in any case. All of
    /// them work on other agents, so one switch for that kind turns them off for everybody.
    pub fn read(settings: &Map<String, Value>, provider: Option<&str>) -> Self {
        let switches = Switches::read(settings);
        let Some(provider) = provider else {
            return Self {
                on: switches.of_agents,
                without: vec![],
            };
        };
        let providers = settings.get("providers");
        let own = providers.and_then(|all| all.get(provider)?.get("paseoTools"));
        let own = |name: &str| own.and_then(|own| own.get(name));
        let without = own("disabledTools").and_then(Value::as_array);
        let without = without.into_iter().flatten().filter_map(Value::as_str);
        Self {
            on: switches.of_agents
                && switches.are_on
                && own("enabled") != Some(&Value::Bool(false)),
            without: without.map(str::to_owned).collect(),
        }
    }

    /// Whether there is any tool at all.
    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn allow(&self, tool: &str) -> bool {
        self.on && !self.without.iter().any(|name| name == tool)
    }
}

fn find<'a>(settings: &'a Map<String, Value>, path: &str) -> Option<&'a Value> {
    let (part, rest) = path.split_once('/')?;
    settings.get(part)?.pointer(&format!("/{rest}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_user_decides_which_tools_agents_have() {
        let read = |settings: Value, provider| Rules::read(settings.as_object().unwrap(), provider);
        let agent = Some("claude");
        assert!(read(json!({}), agent).allow("list_agents"));
        for off in [
            json!({ "mcp": { "injectIntoAgents": false } }),
            json!({ "tools": { "enabled": false }, "mcp": { "injectIntoAgents": true } }),
            json!({ "providers": { "claude": { "paseoTools": { "enabled": false } } } }),
        ] {
            assert!(!read(off.clone(), agent).is_on(), "{off}");
            assert!(read(off, None).is_on());
        }
        let on = json!({ "tools": { "enabled": true }, "mcp": { "injectIntoAgents": false } });
        assert!(read(on, agent).is_on());
        let group = json!({ "tools": { "groups": { "orchestration": false } } });
        assert!(!read(group.clone(), agent).is_on() && !read(group, None).is_on());

        let some = json!({
            "providers": { "claude": { "paseoTools": { "disabledTools": ["kill_agent"] } } },
        });
        let rules = read(some.clone(), agent);
        assert!(rules.allow("list_agents") && !rules.allow("kill_agent"));
        assert!(read(some, Some("codex")).allow("kill_agent"));
    }
}
