//! The options that Paseo lets a user set for Codex, and what may be in each of them.

use serde_json::{Map, Value};

use super::ID;
use super::setup::{NORMAL, PLAN, SPEED};
use crate::providers::{ProviderError, invalid_at, option_in};

/// The speed's name before there were more than two.
pub const OLD_SPEED: &str = "fast_mode";

/// What an option may be.
enum Shape {
    Flag,
    Text,
    OneOf(&'static [&'static str]),
    Texts,
    /// Names that the user chose, each with one of these values.
    Names(&'static [&'static str]),
    /// Only these. None of them has to be there, except with [`Shape::Only`].
    Fields(&'static [(&'static str, Shape)]),
    /// This one field, which has to be there.
    Only(&'static str, &'static Shape),
    Either(&'static Shape, &'static Shape),
}

use Shape::{Either, Fields, Flag, Names, OneOf, Only, Text, Texts};

const RULES: &[&str] = &["allow", "deny"];

const OPTIONS: Shape = Fields(&[
    (SPEED, Text),
    (PLAN, Flag),
    (
        "approval_policy",
        Either(
            &OneOf(&["untrusted", "on-request", "never"]),
            &Only(
                "granular",
                &Fields(&[
                    ("sandbox_approval", Flag),
                    ("rules", Flag),
                    ("mcp_elicitations", Flag),
                    ("request_permissions", Flag),
                    ("skill_approval", Flag),
                ]),
            ),
        ),
    ),
    (
        "sandbox_mode",
        OneOf(&["read-only", "workspace-write", "danger-full-access"]),
    ),
    (
        "sandbox_workspace_write",
        Fields(&[
            ("writable_roots", Texts),
            ("network_access", Flag),
            ("exclude_slash_tmp", Flag),
            ("exclude_tmpdir_env_var", Flag),
        ]),
    ),
    (
        "web_search",
        OneOf(&["disabled", "cached", "indexed", "live"]),
    ),
    (
        "features",
        Fields(&[
            (
                "network_proxy",
                Either(
                    &Flag,
                    &Fields(&[
                        ("enabled", Flag),
                        ("proxy_url", Text),
                        ("socks_url", Text),
                        ("enable_socks5", Flag),
                        ("enable_socks5_udp", Flag),
                        ("allow_local_binding", Flag),
                        ("allow_upstream_proxy", Flag),
                        ("dangerously_allow_all_unix_sockets", Flag),
                        ("dangerously_allow_non_loopback_proxy", Flag),
                        ("domains", Names(RULES)),
                        ("unix_sockets", Names(RULES)),
                    ]),
                ),
            ),
            ("multi_agent_v2", Flag),
        ]),
    ),
]);

/// Refuses options that Codex does not have, or not with such a value, in Paseo's words.
pub fn check(options: &Map<String, Value>) -> Result<(), ProviderError> {
    let mut issues = vec![];
    OPTIONS.check(Some(&options.clone().into()), "", &mut issues);
    match issues.is_empty() {
        true => Ok(()),
        false => Err(invalid_at(ID, &issues)),
    }
}

/// Gives the speed its present name. Older clients and settings only know one other speed.
pub fn rename_speed(options: &mut Map<String, Value>) -> Result<(), ProviderError> {
    let Some(fast) = options.shift_remove(OLD_SPEED) else {
        return Ok(());
    };
    let speed = match fast {
        Value::Null => Value::Null,
        Value::Bool(fast) => if fast { "fast" } else { NORMAL }.into(),
        _ => {
            let why = "Codex fast_mode must be true, false or null";
            return Err(ProviderError(why.into()));
        }
    };
    options.entry(SPEED).or_insert(speed);
    Ok(())
}

/// Where something is wrong, and what.
type Issue = (String, String);

impl Shape {
    /// `None` is a value that is missing.
    fn check(&self, value: Option<&Value>, path: &str, issues: &mut Vec<Issue>) {
        let mut wrong = |what: String| issues.push((path.into(), what));
        let not = |wanted: &str| {
            let given = kind(value);
            format!("Invalid input: expected {wanted}, received {given}")
        };
        match (self, value) {
            (Flag, Some(Value::Bool(_))) | (Text, Some(Value::String(_))) => {}
            (Flag, _) => wrong(not("boolean")),
            (Text, _) => wrong(not("string")),
            (OneOf(names), _) => {
                let given = value.and_then(Value::as_str);
                if !given.is_some_and(|given| names.contains(&given)) {
                    let names: Vec<_> = names.iter().map(|name| format!("\"{name}\"")).collect();
                    let names = names.join("|");
                    wrong(format!("Invalid option: expected one of {names}"));
                }
            }
            (Texts, Some(Value::Array(texts))) => {
                for (at, text) in texts.iter().enumerate() {
                    Text.check(Some(text), &format!("{path}[{at}]"), issues);
                }
            }
            (Texts, _) => wrong(not("array")),
            (Names(rules), Some(Value::Object(names))) => {
                for (name, rule) in names {
                    OneOf(rules).check(Some(rule), &option_in(path, name), issues);
                }
            }
            (Names(_), _) => wrong(not("record")),
            (Fields(fields), Some(Value::Object(given))) => {
                for (name, shape) in *fields {
                    if let Some(value) = given.get(*name) {
                        shape.check(Some(value), &option_in(path, name), issues);
                    }
                }
                let known = |name: &str| fields.iter().any(|(field, _)| *field == name);
                issues.extend(unknown(given, known).map(|what| (path.into(), what)));
            }
            (Only(name, shape), Some(Value::Object(given))) => {
                shape.check(given.get(*name), &option_in(path, name), issues);
                let known = |other: &str| other == *name;
                issues.extend(unknown(given, known).map(|what| (path.into(), what)));
            }
            (Fields(_) | Only(..), _) => wrong(not("object")),
            (Either(one, other), _) => {
                let (mut first, mut second) = (vec![], vec![]);
                one.check(value, path, &mut first);
                other.check(value, path, &mut second);
                if !first.is_empty() && !second.is_empty() {
                    issues.extend(first.into_iter().chain(second));
                }
            }
        }
    }
}

fn unknown(given: &Map<String, Value>, known: impl Fn(&str) -> bool) -> Option<String> {
    let names = given.keys().filter(|name| !known(name));
    let names: Vec<_> = names.map(|name| format!("\"{name}\"")).collect();
    let keys = if names.len() == 1 { "key" } else { "keys" };
    (!names.is_empty()).then(|| format!("Unrecognized {keys}: {}", names.join(", ")))
}

fn kind(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn issues(options: Value) -> String {
        let checked = check(options.as_object().unwrap());
        let error = checked.err().map(|error| error.0).unwrap_or_default();
        error.replace("Invalid providerOptions for 'codex': ", "")
    }

    #[test]
    fn options_that_codex_has_are_fine() {
        let options = json!({
            "service_tier": "fast",
            "plan_mode": true,
            "approval_policy": { "granular": { "rules": true } },
            "sandbox_workspace_write": { "writable_roots": ["/a"], "network_access": true },
            "features": { "network_proxy": { "domains": { "a.example": "allow" } } },
        });
        assert_eq!(issues(options), "");
        let options = json!({ "approval_policy": "never", "features": { "network_proxy": true } });
        assert_eq!(issues(options), "");
    }

    /// The expected texts are what Paseo's own check says.
    #[test]
    fn others_are_refused_in_paseos_words() {
        let cases = [
            (
                json!({ "effort": "unknown" }),
                r#"providerOptions: Unrecognized key: "effort""#,
            ),
            (
                json!({ "effort": 1, "a-b": 2 }),
                r#"providerOptions: Unrecognized keys: "effort", "a-b""#,
            ),
            (
                json!({ "service_tier": null }),
                "providerOptions.service_tier: Invalid input: expected string, received null",
            ),
            (
                json!({ "approval_policy": { "x": 2 } }),
                "providerOptions.approval_policy: Invalid option: expected one of \
                 \"untrusted\"|\"on-request\"|\"never\"; \
                 providerOptions.approval_policy.granular: Invalid input: expected object, \
                 received undefined; providerOptions.approval_policy: Unrecognized key: \"x\"",
            ),
            (
                json!({ "sandbox_workspace_write": { "writable_roots": ["a", 3], "zip": 1 } }),
                "providerOptions.sandbox_workspace_write.writable_roots[1]: Invalid input: \
                 expected string, received number; providerOptions.sandbox_workspace_write: \
                 Unrecognized key: \"zip\"",
            ),
            (
                json!({ "features": { "network_proxy": {
                    "domains": { "a.b": "x" }, "unix_sockets": [],
                } } }),
                "providerOptions.features.network_proxy: Invalid input: expected boolean, \
                 received object; providerOptions.features.network_proxy.domains[\"a.b\"]: \
                 Invalid option: expected one of \"allow\"|\"deny\"; \
                 providerOptions.features.network_proxy.unix_sockets: Invalid input: expected \
                 record, received array",
            ),
        ];
        for (options, expected) in cases {
            assert_eq!(issues(options), expected);
        }
    }

    #[test]
    fn the_old_speed_counts_unless_there_is_a_new_one() {
        let renamed = |options: Value| {
            let mut options = options.as_object().cloned().unwrap();
            rename_speed(&mut options).map(|()| Value::from(options))
        };
        let fast = json!({ "service_tier": "fast" });
        assert_eq!(renamed(json!({ "fast_mode": true })), Ok(fast.clone()));
        let both = json!({ "fast_mode": false, "service_tier": "fast" });
        assert_eq!(renamed(both), Ok(fast));
        assert!(renamed(json!({ "fast_mode": "yes" })).is_err());
    }
}
