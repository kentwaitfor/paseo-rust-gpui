//! The options that a user can set for OpenCode, and the permissions that they stand for.

use paseo_core::agents::{Setting, ToolPolicy, Unmatched};
use serde_json::{Map, Value, json};

use super::super::shapes::Shape::{self, Either, Fields, Flag, Named, OneOf};
use super::ID;
use crate::providers::ProviderError;

/// The agent works on without asking for permissions.
pub const AUTO_ACCEPT: &str = "auto_accept";
const PERMISSION: &str = "permission";

const EFFECT: Shape = OneOf(&["ask", "allow", "deny"]);
/// One effect for everything, or one for each pattern.
const RULE: Shape = Either(&EFFECT, &Named(&EFFECT));

const OPTIONS: Shape = Fields(&[
    (AUTO_ACCEPT, Flag),
    (
        PERMISSION,
        Either(
            &EFFECT,
            &Fields(&[
                ("read", RULE),
                ("edit", RULE),
                ("glob", RULE),
                ("grep", RULE),
                ("list", RULE),
                ("bash", RULE),
                ("task", RULE),
                ("external_directory", RULE),
                ("todowrite", EFFECT),
                ("question", EFFECT),
                ("webfetch", EFFECT),
                ("websearch", EFFECT),
                ("codesearch", EFFECT),
                ("repo_clone", RULE),
                ("repo_overview", RULE),
                ("lsp", RULE),
                ("doom_loop", EFFECT),
                ("skill", RULE),
            ]),
        ),
    ),
]);

/// Refuses options that OpenCode does not have, in Paseo's words.
pub fn check(options: &Map<String, Value>) -> Result<(), ProviderError> {
    OPTIONS.check_all(ID, options)
}

/// Older versions of Paseo had a mode for accepting everything.
pub fn modernize(mode: &mut Option<String>, options: &mut Map<String, Value>) {
    if mode.as_deref() == Some("full-access") {
        *mode = Some("build".into());
        options.insert(AUTO_ACCEPT.into(), true.into());
    }
}

pub fn accepts_all(options: &Map<String, Value>) -> bool {
    options.get(AUTO_ACCEPT) == Some(&Value::Bool(true))
}

/// What the user can switch in an open conversation.
pub fn settings() -> Vec<Setting> {
    vec![Setting::Toggle {
        key: AUTO_ACCEPT.into(),
        label: "Auto-accept".into(),
        description: None,
        tooltip: None,
        icon: None,
    }]
}

/// The permissions of a conversation. OpenCode takes the last one that fits.
pub fn permissions(options: &Map<String, Value>, policy: Option<&ToolPolicy>) -> Vec<Value> {
    let mut rules = vec![];
    let mut add = |action: &str, resource: &str, effect: &str| {
        rules.push(json!({ "action": action, "resource": resource, "effect": effect }));
    };
    match options.get(PERMISSION) {
        Some(Value::String(effect)) => add("*", "*", effect),
        Some(Value::Object(tools)) => {
            for (tool, rule) in tools {
                let action = match tool.as_str() {
                    "bash" => "shell",
                    "task" => "subagent",
                    tool => tool,
                };
                match rule {
                    Value::String(effect) => add(action, "*", effect),
                    Value::Object(patterns) => {
                        for (pattern, effect) in patterns {
                            add(action, pattern, effect.as_str().unwrap_or("ask"));
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    for (server, tool) in policy
        .iter()
        .flat_map(|policy| policy.approved_on_servers())
    {
        add(&server_tool(server, tool), "*", "allow");
    }
    // Refusing an open question ends the turn, so if nobody can answer, the agent cannot ask.
    if policy.is_some_and(|policy| policy.unmatched == Some(Unmatched::Deny)) {
        add("question", "*", "deny");
    }
    rules
}

/// OpenCode's name for a tool of a tool server.
pub fn server_tool(server: &str, tool: &str) -> String {
    let plain = |name: &str| {
        let allowed = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        // JavaScript counts letters beyond the usual ones twice.
        let letters = name.chars().flat_map(|c| {
            let kept = if allowed(c) { c } else { '_' };
            std::iter::repeat_n(kept, c.len_utf16())
        });
        letters.collect::<String>()
    };
    format!("{}_{}", plain(server), plain(tool))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn wrong_options_are_refused_in_paseos_words() {
        let good = json!({ "auto_accept": true, "permission": {
            "bash": { "git *": "allow", "*": "ask" }, "webfetch": "deny",
        } });
        assert_eq!(check(&map(good)), Ok(()));
        assert_eq!(check(&map(json!({ "permission": "allow" }))), Ok(()));
        assert!(
            check(&map(
                json!({ "permission": { "webfetch": { "*": "ask" } } })
            ))
            .is_err()
        );
        let error = check(&map(json!({ "auto_accept": 1 }))).unwrap_err();
        let expected = "Invalid providerOptions for 'opencode': providerOptions.auto_accept: \
                        Invalid input: expected boolean, received number";
        assert_eq!(error.to_string(), expected);
    }

    #[test]
    fn the_mode_that_accepted_everything_is_an_option_now() {
        let begin = |mode: &str| {
            let mut mode = Some(mode.to_owned());
            let mut options = map(json!({ "auto_accept": false }));
            modernize(&mut mode, &mut options);
            (mode.unwrap(), accepts_all(&options))
        };
        assert_eq!(begin("full-access"), ("build".into(), true));
        assert_eq!(begin("plan"), ("plan".into(), false));
    }

    #[test]
    fn permissions_keep_their_order_and_get_opencodes_names() {
        let options = map(json!({ "permission": {
            "bash": { "*": "ask", "git *": "allow" }, "task": "deny", "edit": "allow",
        } }));
        let found = permissions(&options, None);
        let expected = json!([
            { "action": "shell", "resource": "*", "effect": "ask" },
            { "action": "shell", "resource": "git *", "effect": "allow" },
            { "action": "subagent", "resource": "*", "effect": "deny" },
            { "action": "edit", "resource": "*", "effect": "allow" },
        ]);
        assert_eq!(Value::from(found), expected);
        let all = permissions(&map(json!({ "permission": "deny" })), None);
        let expected = json!([{ "action": "*", "resource": "*", "effect": "deny" }]);
        assert_eq!(Value::from(all), expected);
    }

    #[test]
    fn an_agent_that_nobody_answers_cannot_ask() {
        let policy = ToolPolicy {
            preapproved: vec![],
            unmatched: Some(Unmatched::Deny),
            deny_message: None,
        };
        let found = permissions(&Map::new(), Some(&policy));
        let expected = json!([{ "action": "question", "resource": "*", "effect": "deny" }]);
        assert_eq!(Value::from(found), expected);
        assert_eq!(server_tool("my server", "a.b"), "my_server_a_b");
    }
}
