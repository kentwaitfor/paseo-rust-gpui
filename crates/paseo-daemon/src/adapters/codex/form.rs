//! The form that an answer must have. Codex is stricter than JSON Schema: an object must name all
//! of its fields, and must have every one of them.

use serde_json::{Map, Value};

use crate::providers::ProviderError;

/// Keywords whose value gives names to schemas.
const NAMED: [&str; 5] = [
    "properties",
    "patternProperties",
    "$defs",
    "definitions",
    "dependentSchemas",
];
/// Keywords whose value is a schema or a list of schemas.
const NESTED: [&str; 15] = [
    "items",
    "prefixItems",
    "additionalItems",
    "contains",
    "additionalProperties",
    "unevaluatedProperties",
    "unevaluatedItems",
    "propertyNames",
    "allOf",
    "anyOf",
    "oneOf",
    "not",
    "if",
    "then",
    "else",
];

/// The form as Codex takes it.
pub fn strict(form: &Value) -> Result<Value, ProviderError> {
    let Value::Object(form) = form else {
        let error = "Codex structured outputs require a JSON object schema.";
        return Err(ProviderError(error.into()));
    };
    let form = schema(form, "$")?;
    if !is_object(&form) {
        let error = "Codex structured outputs require a root object schema.";
        return Err(ProviderError(error.into()));
    }
    Ok(form.into())
}

fn is_object(schema: &Map<String, Value>) -> bool {
    let is_object = |kind: &Value| kind == "object";
    schema.get("properties").is_some_and(Value::is_object)
        || schema.get("type").is_some_and(|kind| match kind {
            Value::Array(kinds) => kinds.iter().any(is_object),
            kind => is_object(kind),
        })
}

/// A schema, or something else that stays as it is.
fn node(value: &Value, path: &str) -> Result<Value, ProviderError> {
    match value {
        Value::Object(one) => Ok(schema(one, path)?.into()),
        other => Ok(other.clone()),
    }
}

fn schema(given: &Map<String, Value>, path: &str) -> Result<Map<String, Value>, ProviderError> {
    let mut schema = given.clone();
    for keyword in NAMED {
        if let Some(Value::Object(schemas)) = schema.get_mut(keyword) {
            for (name, child) in schemas {
                *child = node(child, &format!("{path}.{keyword}.{name}"))?;
            }
        }
    }
    for keyword in NESTED {
        let path = format!("{path}.{keyword}");
        match schema.get_mut(keyword) {
            Some(Value::Array(schemas)) => {
                for (index, child) in schemas.iter_mut().enumerate() {
                    *child = node(child, &format!("{path}[{index}]"))?;
                }
            }
            Some(child) => *child = node(child, &path)?,
            None => {}
        }
    }
    if !is_object(&schema) {
        return Ok(schema);
    }
    let others = schema.entry("additionalProperties").or_insert(false.into());
    if *others != false {
        return Err(ProviderError(format!(
            "Codex structured outputs require {path} to set additionalProperties to false for \
             object schemas."
        )));
    }
    let Some(Value::Object(properties)) = schema.get("properties") else {
        return Ok(schema);
    };
    let named = schema.get("required").and_then(Value::as_array);
    let named = named.into_iter().flatten().filter_map(Value::as_str);
    let mut required: Vec<Value> = vec![];
    for name in named.chain(properties.keys().map(String::as_str)) {
        if !required.iter().any(|known| known == name) {
            required.push(name.into());
        }
    }
    schema.insert("required".into(), required.into());
    Ok(schema)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_object_names_and_needs_all_of_its_fields() {
        let literal = json!({ "type": "object", "properties": { "type": "string" } });
        let form = json!({
            "type": "object",
            "properties": {
                "properties": { "type": "string" },
                "list": { "items": { "type": ["object", "null"], "properties": { "a": {} } } },
                "choice": { "anyOf": [{ "properties": { "id": {} }, "required": [7, "id"] }] },
            },
            "required": ["list"],
            "$defs": { "result": { "type": "object", "default": literal } },
        });
        let expected = json!({
            "type": "object",
            "properties": {
                "properties": { "type": "string" },
                "list": { "items": {
                    "type": ["object", "null"],
                    "properties": { "a": {} },
                    "additionalProperties": false,
                    "required": ["a"],
                } },
                "choice": { "anyOf": [{
                    "properties": { "id": {} },
                    "required": ["id"],
                    "additionalProperties": false,
                }] },
            },
            "required": ["list", "properties", "choice"],
            "$defs": { "result": {
                "type": "object",
                "default": literal,
                "additionalProperties": false,
            } },
            "additionalProperties": false,
        });
        assert_eq!(strict(&form).unwrap(), expected);
        assert_eq!(strict(&expected).unwrap(), expected);
    }

    #[test]
    fn a_form_that_codex_cannot_take_is_refused() {
        let refused = |form: Value| strict(&form).unwrap_err().to_string();
        let root = "Codex structured outputs require a root object schema.";
        assert_eq!(refused(json!({ "type": "string" })), root);
        let open = json!({ "oneOf": [{ "type": "object", "additionalProperties": {} }] });
        assert_eq!(
            refused(open),
            "Codex structured outputs require $.oneOf[0] to set additionalProperties to false for \
             object schemas."
        );
    }
}
