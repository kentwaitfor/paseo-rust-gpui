//! Checks what an agent passes to a tool, and says what is wrong in the words of Paseo.

use serde_json::{Map, Value};

use super::{creation, scheduling};

/// `Number.MAX_SAFE_INTEGER`
const MOST: f64 = 9_007_199_254_740_991.0;

/// Finds a mistake in a field that the schema says nothing about.
type Own<'a> = &'a dyn Fn(&str, &mut String) -> Option<String>;

/// Fills in what the schema has a default for. Returns every mistake.
pub fn check(tool: &str, schema: &Value, arguments: &mut Map<String, Value>) -> Result<(), String> {
    let mut mistakes = vec![];
    let own = |field: &str, text: &mut String| {
        let mistake = creation::mistake(tool, field, text).map(str::to_owned);
        mistake.or_else(|| scheduling::mistake(tool, field, text))
    };
    object(schema, arguments, "", Some(&own), &mut mistakes);
    // Fields are only looked at together if each has the right kind.
    let wrong_kind = |mistake: &String| {
        let kinds = [": Invalid input: ", ": Invalid option: "];
        kinds.iter().any(|kind| mistake.contains(kind))
    };
    if !mistakes.iter().any(wrong_kind) {
        mistakes.extend(scheduling::wrong_time(tool, arguments));
    }
    if mistakes.is_empty() {
        Ok(())
    } else {
        Err(mistakes.join(", "))
    }
}

/// Where the first mistake is, and what it is.
pub fn first_mistake(schema: &Value, given: &Map<String, Value>) -> Option<(String, String)> {
    let mut mistakes = vec![];
    object(schema, &mut given.clone(), "", None, &mut mistakes);
    let (path, problem) = mistakes.first()?.split_once(": ")?;
    Some((path.to_owned(), problem.to_owned()))
}

fn object(
    schema: &Value,
    given: &mut Map<String, Value>,
    path: &str,
    own: Option<Own>,
    mistakes: &mut Vec<String>,
) {
    let empty = Map::new();
    let known = schema["properties"].as_object().unwrap_or(&empty);
    let required = |name: &str| {
        let names = schema["required"].as_array();
        names.is_some_and(|names| names.iter().any(|other| other == name))
    };
    for (name, schema) in known {
        if let (Some(own), Some(Value::String(text))) = (own, given.get_mut(name))
            && let Some(mistake) = own(name, text)
        {
            mistakes.push(format!("{}: {mistake}", below(path, name)));
            continue;
        }
        match given.get_mut(name) {
            Some(value) => check_value(schema, value, &below(path, name), mistakes),
            None if !schema["default"].is_null() => {
                given.insert(name.clone(), schema["default"].clone());
            }
            None if required(name) => {
                mistakes.push(wrong(&below(path, name), schema, "undefined"));
            }
            None => {}
        }
    }
    let others = given
        .iter_mut()
        .filter(|(name, _)| !known.contains_key(*name));
    match &schema["additionalProperties"] {
        Value::Bool(false) => {
            let names: Vec<_> = others.map(|(name, _)| format!("\"{name}\"")).collect();
            if !names.is_empty() {
                let s = if names.len() == 1 { "" } else { "s" };
                let start = if path.is_empty() {
                    String::new()
                } else {
                    format!("{path}: ")
                };
                let names = names.join(", ");
                mistakes.push(format!("{start}Unrecognized key{s}: {names}"));
            }
        }
        rest @ Value::Object(_) => {
            for (name, value) in others {
                check_value(rest, value, &below(path, name), mistakes);
            }
        }
        _ => {}
    }
}

fn below(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.into()
    } else {
        format!("{path}.{name}")
    }
}

fn check_value(schema: &Value, value: &mut Value, path: &str, mistakes: &mut Vec<String>) {
    // Something, or `null`.
    if let Some([schema, nothing]) = schema["anyOf"].as_array().map(Vec::as_slice)
        && nothing["type"] == "null"
    {
        if !value.is_null() {
            check_value(schema, value, path, mistakes);
        }
        return;
    }
    if let Some(options) = schema["enum"].as_array() {
        if !options.contains(value) {
            mistakes.push(wrong(path, schema, ""));
        }
        return;
    }
    let fits = |kind: &str| match kind {
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "number" | "integer" => value.is_number(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "null" => value.is_null(),
        _ => true,
    };
    let fits = match &schema["type"] {
        Value::String(kind) => fits(kind),
        Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).any(fits),
        _ => true,
    };
    if !fits {
        mistakes.push(wrong(path, schema, kind_of(value)));
        return;
    }
    let mut size = |kind: &str, unit: &str, found: f64| {
        // Beyond the whole numbers that JavaScript knows exactly.
        let kind = if found > MOST { "int" } else { kind };
        let limits = [
            ("exclusiveMinimum", "Too small", ">"),
            ("minimum", "Too small", ">="),
            ("maximum", "Too big", "<="),
            ("minLength", "Too small", ">="),
            ("maxLength", "Too big", "<="),
        ];
        for (name, problem, sign) in limits {
            let Some(limit) = schema[name].as_f64() else {
                continue;
            };
            let good = match sign {
                ">" => found > limit,
                ">=" => found >= limit,
                _ => found <= limit,
            };
            if !good {
                let to = if unit.is_empty() { "be" } else { "have" };
                mistakes.push(format!(
                    "{path}: {problem}: expected {kind} to {to} {sign}{limit}{unit}"
                ));
            }
        }
    };
    match value {
        // JavaScript counts text in these units.
        Value::String(text) => {
            size("string", " characters", text.encode_utf16().count() as f64);
        }
        Value::Number(number) => {
            let number = number.as_f64().unwrap_or(f64::NAN);
            if schema["type"] == "integer" && number.fract() != 0.0 {
                mistakes.push(format!(
                    "{path}: Invalid input: expected int, received number"
                ));
            } else {
                size("number", "", number);
            }
        }
        Value::Object(fields) => object(schema, fields, path, None, mistakes),
        Value::Array(items) => {
            for (index, item) in items.iter_mut().enumerate() {
                check_value(&schema["items"], item, &format!("{path}.{index}"), mistakes);
            }
        }
        _ => {}
    }
}

/// A value of the wrong kind.
fn wrong(path: &str, schema: &Value, received: &str) -> String {
    if let Some(options) = schema["enum"].as_array() {
        let options: Vec<_> = options.iter().map(Value::to_string).collect();
        let options = options.join("|");
        return format!("{path}: Invalid option: expected one of {options}");
    }
    let kind = match &schema["type"] {
        Value::Array(kinds) => &kinds[0],
        kind => kind,
    };
    let kind = match kind.as_str().unwrap_or_default() {
        "integer" => "number",
        // An object with any names in it.
        "object" if schema["propertyNames"].is_object() => "record",
        kind => kind,
    };
    format!("{path}: Invalid input: expected {kind}, received {received}")
}

pub fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
