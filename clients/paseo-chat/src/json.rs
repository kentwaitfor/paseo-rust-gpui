//! Values and texts, handled as JavaScript does it.

use paseo_protocol::Number;
use serde_json::Value;

/// A number, such as `42` for what came as `42.0`.
pub(crate) fn number(value: &Value) -> String {
    let number = Number(value.as_f64().unwrap_or_default());
    serde_json::to_string(&number).unwrap_or_default()
}

/// Whether there is anything to see in a value.
pub(crate) fn says_something(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(_) | Value::Number(_) => true,
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(list) => list.iter().any(says_something),
        Value::Object(fields) => fields.values().any(says_something),
    }
}

/// A text as it is, and anything else as JSON on several lines.
pub(crate) fn spelled(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => serde_json::to_string_pretty(&plain(other)).unwrap_or_default(),
    }
}

/// The same with numbers as JavaScript has them.
fn plain(value: &Value) -> Value {
    match value {
        Value::Number(_) => {
            serde_json::to_value(Number(value.as_f64().unwrap_or_default())).unwrap_or_default()
        }
        Value::Array(list) => list.iter().map(plain).collect(),
        Value::Object(fields) => {
            let fields = fields.iter();
            fields
                .map(|(key, value)| (key.clone(), plain(value)))
                .collect()
        }
        other => other.clone(),
    }
}

/// Without the spaces at both ends.
pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(|char: char| char == '\u{feff}' || (char.is_whitespace() && char != '\u{85}'))
}
