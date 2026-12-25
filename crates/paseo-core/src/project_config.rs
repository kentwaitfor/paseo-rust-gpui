//! What a project's `paseo.json` may hold, by Paseo's own rules.

use std::time::Duration;

use serde_json::{Map, Value, json};

/// The file is small on purpose. In bytes.
pub const LARGEST: usize = 256 * 1024;

/// A `paseo.json` in its two forms.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// As the user edits it. `None` if a part of it is wrong, because saving would lose that part.
    pub to_edit: Option<Value>,
    /// As Paseo uses it. What is wrong counts as missing.
    pub to_use: Value,
}

#[derive(Debug)]
struct Wrong;

type Read = Result<Value, Wrong>;

pub fn check(mut file: Value) -> Checked {
    whole_numbers(&mut file);
    let parts = ["worktree", "scripts", "metadataGeneration"];
    let to_edit = fields(&file, &parts, |name, value| match name {
        "worktree" => worktree(value),
        "scripts" => each(value, script_entry),
        _ => Ok(metadata(value)),
    });
    let to_use = fields(&file, &parts, |name, value| {
        Ok(match name {
            "worktree" => worktree_to_use(value),
            "scripts" => each(value, |script| {
                Ok(script_entry(script).unwrap_or_else(|Wrong| json!({})))
            })
            .unwrap_or_else(|Wrong| json!({})),
            _ => metadata(value),
        })
    });
    Checked {
        to_edit: to_edit.ok(),
        to_use: to_use.unwrap_or_else(|Wrong| json!({})),
    }
}

/// The commands that prepare a new worktree.
pub fn setup(config: &Value) -> Vec<String> {
    commands(config["worktree"].get("setup"))
}

/// The commands that clean up before a worktree is deleted.
pub fn teardown(config: &Value) -> Vec<String> {
    commands(config["worktree"].get("teardown"))
}

/// How long all of [`teardown`] may take together.
pub fn teardown_limit(config: &Value) -> Duration {
    let chosen = config["worktree"]["teardownTimeoutMs"].as_u64();
    Duration::from_millis(chosen.unwrap_or(60_000))
}

/// The terminals that open in a new worktree, each with its name and the command in it.
pub fn terminals(config: &Value) -> Vec<(Option<String>, String)> {
    let text = |value: &Value| {
        let text = value.as_str()?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    let all = config["worktree"]
        .get("terminals")
        .and_then(Value::as_array);
    let all = all.into_iter().flatten();
    all.filter_map(|one| Some((text(&one["name"]), text(&one["command"])?)))
        .collect()
}

/// JavaScript writes 1.0 as 1.
pub fn whole_numbers(value: &mut Value) {
    match value {
        Value::Number(number) => {
            let whole = number.as_f64().filter(|_| number.is_f64());
            let whole = whole.filter(|it| it.fract() == 0.0 && it.abs() < 9e15);
            if let Some(whole) = whole {
                *value = (whole as i64).into();
            }
        }
        Value::Array(all) => all.iter_mut().for_each(whole_numbers),
        Value::Object(all) => all.values_mut().for_each(whole_numbers),
        _ => {}
    }
}

/// Reads the `known` fields of an object, and keeps the others as they are. The known ones come first,
/// as in a file that Paseo has saved.
fn fields(of: &Value, known: &[&str], read: impl Fn(&str, &Value) -> Read) -> Read {
    let of = of.as_object().ok_or(Wrong)?;
    let mut all = Map::new();
    for name in known {
        if let Some(value) = of.get(*name) {
            all.insert((*name).into(), read(name, value)?);
        }
    }
    let others = of
        .iter()
        .filter(|(name, _)| !known.contains(&name.as_str()));
    all.extend(others.map(|(name, value)| (name.clone(), value.clone())));
    Ok(all.into())
}

fn each(of: &Value, read: impl Fn(&Value) -> Read) -> Read {
    let of = of.as_object().ok_or(Wrong)?.iter();
    let all = of.map(|(name, value)| Ok((name.clone(), read(value)?)));
    Ok(all.collect::<Result<Map<_, _>, _>>()?.into())
}

fn script_entry(value: &Value) -> Read {
    fields(value, &["type", "command", "port"], |_, value| {
        Ok(value.clone())
    })
}

const WORKTREE: [&str; 5] = [
    "setup",
    "teardown",
    "teardownTimeoutMs",
    "terminals",
    "servicePorts",
];

fn worktree(value: &Value) -> Read {
    fields(value, &WORKTREE, |name, value| match name {
        "setup" | "teardown" => {
            let list = value.as_array();
            let is_list = list.is_some_and(|list| list.iter().all(Value::is_string));
            match value.is_string() || is_list {
                true => Ok(value.clone()),
                false => Err(Wrong),
            }
        }
        "servicePorts" => service_ports(value).ok_or(Wrong),
        _ => Ok(value.clone()),
    })
}

fn worktree_to_use(value: &Value) -> Value {
    let read = fields(value, &WORKTREE, |name, value| match name {
        "servicePorts" => service_ports(value).ok_or(Wrong),
        _ => Ok(value.clone()),
    });
    let mut read = read.unwrap_or_else(|Wrong| json!({}));
    for name in ["setup", "teardown"] {
        read[name] = commands(read.get(name)).into();
    }
    let limit = read.get("teardownTimeoutMs").and_then(Value::as_i64);
    if limit.is_none_or(|limit| !(1..=2_147_483_647).contains(&limit))
        && let Some(read) = read.as_object_mut()
    {
        read.shift_remove("teardownTimeoutMs");
    }
    read
}

fn commands(value: Option<&Value>) -> Vec<String> {
    let all = match value {
        Some(Value::Array(all)) => all.as_slice(),
        Some(one) => std::slice::from_ref(one),
        None => &[],
    };
    let texts = all.iter().filter_map(Value::as_str);
    let texts = texts.filter(|text| !text.trim().is_empty());
    texts.map(str::to_owned).collect()
}

/// How the ports of services are chosen, tidied up. `None` if Paseo does not take it.
pub fn service_ports(value: &Value) -> Option<Value> {
    let value = value.as_object()?;
    let mut read = Map::new();
    if let Some(range) = value.get("range") {
        let range = range.as_str()?.trim();
        let (first, last) = range.split_once('-')?;
        let (first, last) = (tcp_port(first)?, tcp_port(last)?);
        if first > last {
            return None;
        }
        read.insert("range".into(), range.into());
    }
    if let Some(script) = value.get("portScript") {
        let script = script.as_str()?.trim();
        if script.is_empty() {
            return None;
        }
        read.insert("portScript".into(), script.into());
    }
    (!read.is_empty()).then(|| read.into())
}

fn tcp_port(text: &str) -> Option<u16> {
    let is_number = (1..=5).contains(&text.len()) && text.bytes().all(|one| one.is_ascii_digit());
    let port = is_number.then(|| text.parse().ok())??;
    (port > 0).then_some(port)
}

fn metadata(value: &Value) -> Value {
    let parts = ["title", "branchName", "commitMessage", "pullRequest"];
    let read = fields(value, &parts, |_, value| {
        let instructions = value.get("instructions");
        let is_right = value.is_object() && instructions.is_none_or(Value::is_string);
        Ok(if is_right { value.clone() } else { json!({}) })
    });
    read.unwrap_or_else(|Wrong| json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminals_need_a_command_but_no_name() {
        let config = json!({ "worktree": { "terminals": [
            { "name": " logs ", "command": " tail -f log " }, { "command": "ls" },
            { "name": "none" }, { "command": " " }, 4, null,
        ] } });
        let expected = [
            (Some("logs".into()), "tail -f log".into()),
            (None, "ls".into()),
        ];
        assert_eq!(terminals(&config), expected);
        assert_eq!(terminals(&Value::Null), []);
    }

    #[test]
    fn a_right_file_stays_as_it_is_but_for_the_order() {
        let file = json!({
            "own": 1.0,
            "scripts": { "b": { "note": 1, "command": "b" }, "a": {} },
            "worktree": { "setup": "one", "own": true, "teardownTimeoutMs": "soon" },
        });
        let checked = check(file);
        let expected = r#"{"worktree":{"setup":"one","teardownTimeoutMs":"soon","own":true},"scripts":{"b":{"command":"b","note":1},"a":{}},"own":1}"#;
        assert_eq!(checked.to_edit.unwrap().to_string(), expected);
        let worktree = json!({ "setup": ["one"], "teardown": [], "own": true });
        assert_eq!(checked.to_use["worktree"], worktree);
        assert_eq!(setup(&checked.to_use), ["one"]);
    }

    #[test]
    fn what_is_wrong_cannot_be_edited_and_counts_as_missing() {
        let empty = json!({ "setup": [], "teardown": [] });
        let cases = [
            (json!([]), json!({})),
            (json!({ "scripts": [] }), json!({ "scripts": {} })),
            (
                json!({ "scripts": { "a": null, "b": { "command": "b" } } }),
                json!({ "scripts": { "a": {}, "b": { "command": "b" } } }),
            ),
            (json!({ "worktree": null }), json!({ "worktree": empty })),
            (
                json!({ "worktree": { "setup": ["a", 1, " "] } }),
                json!({ "worktree": { "setup": ["a"], "teardown": [] } }),
            ),
            (
                json!({ "worktree": { "setup": "a", "servicePorts": {} } }),
                json!({ "worktree": empty }),
            ),
        ];
        for (file, to_use) in cases {
            let expected = Checked {
                to_edit: None,
                to_use,
            };
            assert_eq!(check(file.clone()), expected, "{file}");
        }
        let names = json!({ "metadataGeneration": { "title": { "instructions": 1 }, "own": 2 } });
        let expected = json!({ "metadataGeneration": { "title": {}, "own": 2 } });
        assert_eq!(check(names).to_edit, Some(expected));
    }

    #[test]
    fn ports_come_from_a_range_or_a_program() {
        let read = |range: &str| service_ports(&json!({ "range": range }));
        assert_eq!(read(" 3000-3010 "), Some(json!({ "range": "3000-3010" })));
        for wrong in ["3000", "0-1", "2-1", "1-65536", "1 - 2", "a-b", "000001-2"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
        let program = json!({ "portScript": " ./port ", "own": 1 });
        assert_eq!(
            service_ports(&program),
            Some(json!({ "portScript": "./port" }))
        );
        assert_eq!(service_ports(&json!({ "portScript": " " })), None);
    }
}
