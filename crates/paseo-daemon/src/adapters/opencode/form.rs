//! Whether the wanted form of an answer is a JSON schema of draft 7. Paseo has Ajv compile it before the turn begins,
//! so the reasons here are in Ajv's words.
//!
//! Three things that Ajv refuses are let through: a wrong regular expression, for which the words come from the
//! JavaScript engine, a missing reference in a schema with an inner `$id`, and two schemas with the same `$anchor`.

use std::collections::{BTreeSet, HashSet};
use std::sync::Mutex;

use serde_json::{Map, Value, json};

use super::super::child::lock;

/// The names of the specification itself.
const SPECIFICATION: [&str; 2] = [
    "http://json-schema.org/draft-07/schema",
    "http://json-schema.org/schema",
];
const TYPES: [&str; 7] = [
    "array", "boolean", "integer", "null", "number", "object", "string",
];

/// What the value of a keyword has to be.
#[derive(Clone, Copy)]
enum Kind {
    Text,
    Flag,
    Number,
    AboveZero,
    Count,
    /// Different texts.
    Names,
    /// Different values, at least one.
    Choices,
    Types,
    List,
    Schema,
    Schemas,
    SchemaOrSchemas,
    SchemaOrNames,
    /// A schema for each name.
    Named,
    /// A schema or names for each name.
    Dependencies,
}

/// In the order in which Ajv looks at them.
const KEYWORDS: [(&str, Kind); 42] = {
    use Kind::*;
    [
        ("$id", Text),
        ("$schema", Text),
        ("$ref", Text),
        ("$comment", Text),
        ("title", Text),
        ("description", Text),
        ("readOnly", Flag),
        ("examples", List),
        ("multipleOf", AboveZero),
        ("maximum", Number),
        ("exclusiveMaximum", Number),
        ("minimum", Number),
        ("exclusiveMinimum", Number),
        ("maxLength", Count),
        ("minLength", Count),
        ("pattern", Text),
        ("additionalItems", Schema),
        ("items", SchemaOrSchemas),
        ("maxItems", Count),
        ("minItems", Count),
        ("uniqueItems", Flag),
        ("contains", Schema),
        ("maxProperties", Count),
        ("minProperties", Count),
        ("required", Names),
        ("additionalProperties", Schema),
        ("definitions", Named),
        ("properties", Named),
        ("patternProperties", Named),
        ("dependencies", Dependencies),
        ("propertyNames", Schema),
        ("enum", Choices),
        ("type", Types),
        ("format", Text),
        ("contentMediaType", Text),
        ("contentEncoding", Text),
        ("if", Schema),
        ("then", Schema),
        ("else", Schema),
        ("allOf", Schemas),
        ("anyOf", Schemas),
        ("oneOf", Schemas),
    ]
};

/// Refuses what is no schema, with the reason.
pub fn check(form: &Value) -> Result<(), String> {
    let root = match form {
        Value::Bool(_) => return Ok(()),
        Value::Object(root) => root,
        _ => return Err("The form of the answer has to be a JSON schema".into()),
    };
    let id = match root.get("$id") {
        None => "",
        Some(Value::String(id)) => without_hash(id),
        Some(_) => return Err("schema $id must be string".into()),
    };
    keep(id)?;
    match root.get("$schema") {
        None => {}
        Some(Value::String(draft)) => {
            let name = without_hash(draft);
            if !name.is_empty() && !is_kept(name) {
                return Err(format!("no schema with key or ref \"{draft}\""));
            }
        }
        Some(_) => return Err("$schema must be a string".into()),
    }
    let mut wrong = vec![];
    schema(form, "data", &mut wrong);
    if !wrong.is_empty() {
        return Err(format!("schema is invalid: {}", wrong.join(", ")));
    }
    let mut names = HashSet::new();
    anchors(form, &mut names);
    Uses {
        root: form,
        id,
        has_inner_ids: has_inner_ids(form, true),
        anchors: names,
        seen: HashSet::new(),
    }
    .schema(form)
}

fn without_hash(id: &str) -> &str {
    let short = id.strip_suffix('/').unwrap_or(id);
    short.strip_suffix('#').unwrap_or(id)
}

/// The names of all schemas so far.
static KNOWN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Ajv keeps each schema that has a name, and takes no second one with that name.
fn keep(id: &str) -> Result<(), String> {
    if id.is_empty() || id.starts_with('#') {
        return Ok(());
    }
    if SPECIFICATION.contains(&id) || !lock(&KNOWN).insert(id.into()) {
        return Err(format!("schema with key or id \"{id}\" already exists"));
    }
    Ok(())
}

/// Whether a schema with this name was here before.
fn is_kept(id: &str) -> bool {
    let start = id.split('#').next().unwrap_or(id);
    let known = lock(&KNOWN);
    SPECIFICATION.contains(&start) || known.contains(start)
}

fn has_inner_ids(value: &Value, is_top: bool) -> bool {
    match value {
        Value::Object(all) => {
            !is_top && all.get("$id").is_some_and(Value::is_string)
                || all.values().any(|value| has_inner_ids(value, false))
        }
        Value::Array(all) => all.iter().any(|value| has_inner_ids(value, false)),
        _ => false,
    }
}

fn anchors<'a>(value: &'a Value, found: &mut HashSet<&'a str>) {
    match value {
        Value::Object(all) => {
            let names = ["$anchor", "$dynamicAnchor"];
            found.extend(names.iter().filter_map(|name| all.get(*name)?.as_str()));
            all.values().for_each(|value| anchors(value, found));
        }
        Value::Array(all) => all.iter().for_each(|value| anchors(value, found)),
        _ => {}
    }
}

fn schema(value: &Value, at: &str, wrong: &mut Vec<String>) {
    let Value::Object(all) = value else {
        if !value.is_boolean() {
            wrong.push(format!("{at} must be object,boolean"));
        }
        return;
    };
    for (name, kind) in KEYWORDS.into_iter().chain([("not", Kind::Schema)]) {
        if let Some(value) = all.get(name) {
            keyword(kind, value, &format!("{at}/{name}"), wrong);
        }
    }
}

fn keyword(kind: Kind, value: &Value, at: &str, wrong: &mut Vec<String>) {
    let mut must = |what: &str| wrong.push(format!("{at} must {what}"));
    match kind {
        Kind::Text if !value.is_string() => must("be string"),
        Kind::Flag if !value.is_boolean() => must("be boolean"),
        Kind::Number | Kind::AboveZero if !value.is_number() => must("be number"),
        Kind::AboveZero if value.as_f64() <= Some(0.0) => must("be > 0"),
        Kind::List if !value.is_array() => must("be array"),
        Kind::Text | Kind::Flag | Kind::Number | Kind::AboveZero | Kind::List => {}
        Kind::Count => {
            let number = value.as_f64();
            if number.is_none_or(|number| number.fract() != 0.0) {
                must("be integer");
            }
            if number.is_some_and(|number| number < 0.0) {
                must("be >= 0");
            }
        }
        Kind::Names => {
            let Value::Array(all) = value else {
                return must("be array");
            };
            for (index, value) in all.iter().enumerate() {
                keyword(Kind::Text, value, &format!("{at}/{index}"), wrong);
            }
            different(same_names(all), at, wrong);
        }
        Kind::Choices => {
            let Value::Array(all) = value else {
                return must("be array");
            };
            some(all, at, wrong);
            different(same_pair(all), at, wrong);
        }
        Kind::Types => one_of(at, wrong, |wrong| {
            let is_type = |value: &Value| value.as_str().is_some_and(|name| TYPES.contains(&name));
            let is_not = |at: &str| format!("{at} must be equal to one of the allowed values");
            if is_type(value) {
                return true;
            }
            wrong.push(is_not(at));
            let Value::Array(all) = value else {
                wrong.push(format!("{at} must be array"));
                return false;
            };
            let before = wrong.len();
            some(all, at, wrong);
            for (index, _) in all.iter().enumerate().filter(|(_, one)| !is_type(one)) {
                wrong.push(is_not(&format!("{at}/{index}")));
            }
            different(same_pair(all), at, wrong);
            wrong.len() == before
        }),
        Kind::Schema => schema(value, at, wrong),
        Kind::Schemas => {
            let Value::Array(all) = value else {
                return must("be array");
            };
            some(all, at, wrong);
            for (index, value) in all.iter().enumerate() {
                schema(value, &format!("{at}/{index}"), wrong);
            }
        }
        Kind::SchemaOrSchemas => either(Kind::Schema, Kind::Schemas, value, at, wrong),
        Kind::SchemaOrNames => either(Kind::Schema, Kind::Names, value, at, wrong),
        Kind::Named | Kind::Dependencies => {
            let Value::Object(all) = value else {
                return must("be object");
            };
            let inner = match kind {
                Kind::Named => Kind::Schema,
                _ => Kind::SchemaOrNames,
            };
            for (name, value) in all {
                let name = name.replace('~', "~0").replace('/', "~1");
                keyword(inner, value, &format!("{at}/{name}"), wrong);
            }
        }
    }
}

/// `is_right` adds what is wrong, which only counts if nothing fits.
fn one_of(at: &str, wrong: &mut Vec<String>, is_right: impl FnOnce(&mut Vec<String>) -> bool) {
    let before = wrong.len();
    if is_right(wrong) {
        wrong.truncate(before);
    } else {
        wrong.push(format!("{at} must match a schema in anyOf"));
    }
}

fn either(first: Kind, second: Kind, value: &Value, at: &str, wrong: &mut Vec<String>) {
    one_of(at, wrong, |wrong| {
        [first, second].into_iter().any(|kind| {
            let before = wrong.len();
            keyword(kind, value, at, wrong);
            wrong.len() == before
        })
    });
}

fn some(all: &[Value], at: &str, wrong: &mut Vec<String>) {
    if all.is_empty() {
        wrong.push(format!("{at} must NOT have fewer than 1 items"));
    }
}

/// Ajv looks from the end, and names one pair only.
fn same_pair(all: &[Value]) -> Option<(usize, usize)> {
    (0..all.len())
        .rev()
        .find_map(|last| Some(((0..last).rev().find(|at| all[*at] == all[last])?, last)))
}

/// Among texts, it names the pair in the other order.
fn same_names(all: &[Value]) -> Option<(usize, usize)> {
    (0..all.len()).rev().find_map(|first| {
        let is_same = |at: &usize| all[first].is_string() && all[*at] == all[first];
        Some(((first + 1..all.len()).find(is_same)?, first))
    })
}

fn different(pair: Option<(usize, usize)>, at: &str, wrong: &mut Vec<String>) {
    if let Some((one, other)) = pair {
        wrong.push(format!(
            "{at} must NOT have duplicate items (items ## {one} and {other} are identical)"
        ));
    }
}

/// What a keyword does with the schemas in its value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holds {
    Nothing,
    One,
    Many,
    Named,
}

/// The keywords that do something, in the order in which Ajv uses them, and the types that their values can have.
const RULES: [(&str, &[&str], Holds); 37] = {
    use Holds::*;
    const SCHEMA: &[&str] = &["object", "boolean"];
    const NUMBER: &[&str] = &["number"];
    [
        ("$comment", &[], Nothing),
        ("id", &[], Nothing),
        ("$ref", &["string"], Nothing),
        ("type", &["string", "array"], Nothing),
        ("nullable", &["boolean"], Nothing),
        ("const", &[], Nothing),
        ("enum", &["array"], Nothing),
        ("not", SCHEMA, One),
        ("anyOf", &["array"], Many),
        ("oneOf", &["array"], Many),
        ("allOf", &["array"], Many),
        ("if", SCHEMA, One),
        ("then", SCHEMA, One),
        ("else", SCHEMA, One),
        ("maximum", NUMBER, Nothing),
        ("minimum", NUMBER, Nothing),
        ("exclusiveMaximum", NUMBER, Nothing),
        ("exclusiveMinimum", NUMBER, Nothing),
        ("multipleOf", NUMBER, Nothing),
        ("format", &["string"], Nothing),
        ("maxLength", NUMBER, Nothing),
        ("minLength", NUMBER, Nothing),
        ("pattern", &["string"], Nothing),
        ("maxItems", NUMBER, Nothing),
        ("minItems", NUMBER, Nothing),
        ("additionalItems", &["boolean", "object"], One),
        ("items", &["object", "array", "boolean"], Many),
        ("contains", SCHEMA, One),
        ("uniqueItems", &["boolean"], Nothing),
        ("maxProperties", NUMBER, Nothing),
        ("minProperties", NUMBER, Nothing),
        ("required", &["array"], Nothing),
        ("propertyNames", SCHEMA, One),
        ("additionalProperties", &["boolean", "object"], One),
        ("dependencies", &["object"], Named),
        ("properties", &["object"], Named),
        ("patternProperties", &["object"], Named),
    ]
};

fn type_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn is_rule(name: &str) -> bool {
    RULES.iter().any(|(rule, ..)| *rule == name)
}

fn allows_all(schema: &Value) -> bool {
    match schema {
        Value::Object(all) => !all.keys().any(|name| is_rule(name)),
        schema => *schema == Value::Bool(true),
    }
}

/// The parts of a schema that are used. What only waits among the definitions is not looked at.
struct Uses<'a> {
    root: &'a Value,
    id: &'a str,
    has_inner_ids: bool,
    anchors: HashSet<&'a str>,
    seen: HashSet<&'a str>,
}

impl<'a> Uses<'a> {
    fn schema(&mut self, value: &'a Value) -> Result<(), String> {
        let Value::Object(all) = value else {
            return Ok(());
        };
        if allows_all(value) {
            return Ok(());
        }
        check_type(all)?;
        if is_reference(all) {
            return self.reference(&all["$ref"]);
        }
        for (name, types, holds) in RULES {
            let Some(value) = all.get(name) else {
                continue;
            };
            if !types.is_empty() && !types.contains(&type_of(value)) {
                return Err(format!("{name} value must be {}", json!(types)));
            }
            let is_used = match name {
                "id" => {
                    let why = "NOT SUPPORTED: keyword \"id\", use \"$id\" for schema ID";
                    return Err(why.into());
                }
                "$ref" => {
                    self.reference(value)?;
                    continue;
                }
                "enum" if value.as_array().is_some_and(Vec::is_empty) => {
                    return Err("enum must have non-empty array".into());
                }
                "if" => ["then", "else"]
                    .iter()
                    .any(|name| all.get(*name).is_some_and(|value| !allows_all(value))),
                "then" | "else" => all.contains_key("if"),
                "additionalItems" => all.get("items").is_some_and(Value::is_array),
                "anyOf" => !value.as_array().into_iter().flatten().any(allows_all),
                _ => true,
            };
            match (holds, value) {
                _ if !is_used => {}
                (Holds::Many, Value::Array(all)) => {
                    all.iter().try_for_each(|value| self.schema(value))?;
                }
                (Holds::Named, Value::Object(all)) => {
                    all.values().try_for_each(|value| self.schema(value))?;
                }
                (Holds::Nothing, _) => {}
                _ => self.schema(value)?,
            }
        }
        Ok(())
    }

    fn reference(&mut self, name: &'a Value) -> Result<(), String> {
        let Value::String(name) = name else {
            return Err("$ref value must be [\"string\"]".into());
        };
        if self.has_inner_ids || !self.seen.insert(name) {
            return Ok(());
        }
        let place = match self.find(name) {
            Found::Elsewhere => return Ok(()),
            Found::Here(place) => place,
            Found::Nowhere => {
                let from = if self.id.is_empty() { "#" } else { self.id };
                return Err(format!("can't resolve reference {name} from id {from}"));
            }
        };
        let mut passed = HashSet::from([&**name]);
        let mut next = place;
        while let Value::Object(all) = next
            && is_reference(all)
            && let Some(name) = all["$ref"].as_str()
            && let Found::Here(place) = self.find(name)
        {
            if !passed.insert(name) {
                return Err("Maximum call stack size exceeded".into());
            }
            next = place;
        }
        self.schema(place)
    }

    fn find(&self, name: &str) -> Found<'a> {
        let name = without_hash(name);
        if let Some(path) = name.strip_prefix("#/") {
            return at_pointer(self.root, path).map_or(Found::Nowhere, Found::Here);
        }
        let is_known = match name.strip_prefix('#') {
            Some(anchor) => self.anchors.contains(anchor),
            // It can also be beside a schema that has a name.
            None => name.is_empty() || !self.id.is_empty() || is_kept(name),
        };
        if is_known {
            Found::Elsewhere
        } else {
            Found::Nowhere
        }
    }
}

enum Found<'a> {
    Here(&'a Value),
    /// The whole schema, or one that was fine before.
    Elsewhere,
    Nowhere,
}

/// Nothing but a reference counts in it.
fn is_reference(all: &Map<String, Value>) -> bool {
    all.contains_key("$ref") && !all.keys().any(|name| name != "$ref" && is_rule(name))
}

fn check_type(all: &Map<String, Value>) -> Result<(), String> {
    let types: Vec<_> = match all.get("type") {
        Some(Value::Array(types)) => types.iter().collect(),
        Some(one) => vec![one],
        None => vec![],
    };
    let is_type = |one: &&Value| one.as_str().is_some_and(|one| TYPES.contains(&one));
    if !types.iter().all(is_type) {
        let types: Vec<_> = types
            .iter()
            .map(|one| one.as_str().map_or_else(|| one.to_string(), str::to_owned))
            .collect();
        let types = types.join(",");
        return Err(format!("type must be JSONType or JSONType[]: {types}"));
    }
    let nullable = all.get("nullable");
    if types.iter().any(|one| *one == "null") {
        if nullable == Some(&Value::Bool(false)) {
            return Err("type: null contradicts nullable: false".into());
        }
    } else if types.is_empty() && nullable.is_some() {
        return Err("\"nullable\" cannot be used without \"type\"".into());
    }
    Ok(())
}

fn at_pointer<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut place = root;
    for part in path.split('/') {
        let part = decoded(part).replace("~1", "/").replace("~0", "~");
        place = match place {
            Value::Object(all) => all.get(&part)?,
            Value::Array(all) => all.get(part.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(place)
}

/// Without its percent signs.
fn decoded(text: &str) -> String {
    let mut bytes = vec![];
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        let code = match (first, after) {
            (b'%', [high, low, ..]) => std::str::from_utf8(&[*high, *low])
                .ok()
                .and_then(|code| u8::from_str_radix(code, 16).ok()),
            _ => None,
        };
        bytes.push(code.unwrap_or(*first));
        rest = &after[if code.is_some() { 2 } else { 0 }..];
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ajv 8.20.0 gave these answers, with Paseo's settings.
    #[test]
    fn a_wrong_schema_is_refused_in_the_words_of_ajv() {
        for (form, wrong) in [
            (
                json!({ "minimum": "3" }),
                "schema is invalid: data/minimum must be number",
            ),
            (
                json!({ "multipleOf": 0 }),
                "schema is invalid: data/multipleOf must be > 0",
            ),
            (
                json!({ "anyOf": [] }),
                "schema is invalid: data/anyOf must NOT have fewer than 1 items",
            ),
            (
                json!({ "required": ["b", "a", "b", "a", "c"] }),
                "schema is invalid: data/required must NOT have duplicate items (items ## 3 and 1 are identical)",
            ),
            (
                json!({ "enum": [2, 1, 2, 1, 3] }),
                "schema is invalid: data/enum must NOT have duplicate items (items ## 1 and 3 are identical)",
            ),
            (
                json!({ "items": [] }),
                "schema is invalid: data/items must be object,boolean, data/items must NOT have fewer than 1 items, \
                 data/items must match a schema in anyOf",
            ),
            (json!({ "$schema": 1 }), "$schema must be a string"),
            (json!({ "$id": 1 }), "schema $id must be string"),
            (
                json!({ "$ref": "#x" }),
                "can't resolve reference #x from id #",
            ),
            (
                json!({ "$ref": "other" }),
                "can't resolve reference other from id #",
            ),
            (
                json!({ "$id": "own", "$ref": "#/q" }),
                "can't resolve reference #/q from id own",
            ),
            (
                json!({ "$id": "own" }),
                "schema with key or id \"own\" already exists",
            ),
            (
                json!({ "nullable": true }),
                "\"nullable\" cannot be used without \"type\"",
            ),
            (
                json!({ "type": "null", "nullable": false }),
                "type: null contradicts nullable: false",
            ),
            (
                json!({ "type": "string", "nullable": 1 }),
                "nullable value must be [\"boolean\"]",
            ),
            (
                json!({ "not": { "id": 1 } }),
                "NOT SUPPORTED: keyword \"id\", use \"$id\" for schema ID",
            ),
            (
                json!({ "$ref": "#/$defs/a%2Fb", "$defs": { "a/b": { "type": 3 } } }),
                "type must be JSONType or JSONType[]: 3",
            ),
            (
                json!({ "$ref": "#/definitions/a", "definitions": { "a": { "$ref": "#/definitions/a" } } }),
                "Maximum call stack size exceeded",
            ),
        ] {
            assert_eq!(check(&form).unwrap_err(), wrong, "{form}");
        }
        let nested = json!({ "properties": { "a": { "not": 1 } }, "title": 1 });
        let both = "schema is invalid: data/title must be string, \
                    data/properties/a/not must be object,boolean";
        assert_eq!(check(&nested).unwrap_err(), both);
    }

    #[test]
    fn what_ajv_takes_is_fine() {
        for form in [
            json!(true),
            json!({}),
            json!({ "unknown": 1, "format": "unknown" }),
            json!({ "$schema": "http://json-schema.org/draft-07/schema#" }),
            json!({ "$ref": "http://json-schema.org/draft-07/schema#" }),
            json!({ "properties": { "a": { "$ref": "#" }, "id": { "type": ["string", "null"] } } }),
            json!({ "$ref": "#x", "$defs": { "a": { "$anchor": "x" } } }),
            // Nobody uses it.
            json!({ "$defs": { "a": { "type": 3 } } }),
            json!({ "definitions": { "a": { "$ref": "#/none" } } }),
        ] {
            assert_eq!(check(&form), Ok(()), "{form}");
        }
    }
}
