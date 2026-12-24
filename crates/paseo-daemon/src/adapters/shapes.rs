//! What may be in the options that a user sets for a provider. Wrong ones are refused in the words
//! of Paseo's own check.

use serde_json::{Map, Value};

use crate::providers::{ProviderError, invalid_at, option_in};

/// What an option may be.
pub enum Shape {
    Flag,
    Text,
    TextOrNull,
    /// A whole number above 0.
    Count,
    OneOf(&'static [&'static str]),
    Texts,
    /// Names that the user chose, each with such a value.
    Named(&'static Shape),
    /// Only these. None of them has to be there.
    Fields(&'static [Field]),
    /// Only these, and the one with this name has to be there.
    Needs(&'static str, &'static [Field]),
    Either(&'static Shape, &'static Shape),
}

use Shape::{Count, Either, Fields, Flag, Named, Needs, OneOf, Text, TextOrNull, Texts};

pub type Field = (&'static str, Shape);

/// Where something is wrong, and what.
type Issue = (String, String);

impl Shape {
    /// Refuses a provider's options if they are not like this.
    pub fn check_all(
        &self,
        provider: &str,
        options: &Map<String, Value>,
    ) -> Result<(), ProviderError> {
        let mut issues = vec![];
        self.check(Some(&options.clone().into()), "", &mut issues);
        match issues.is_empty() {
            true => Ok(()),
            false => Err(invalid_at(provider, &issues)),
        }
    }

    /// `None` is a value that is missing.
    fn check(&self, value: Option<&Value>, path: &str, issues: &mut Vec<Issue>) {
        let mut wrong = |what: String| issues.push((path.into(), what));
        let not = |wanted: &str| {
            let given = kind(value);
            format!("Invalid input: expected {wanted}, received {given}")
        };
        match (self, value) {
            (Flag, Some(Value::Bool(_)))
            | (Text | TextOrNull, Some(Value::String(_)))
            | (TextOrNull, Some(Value::Null)) => {}
            (Flag, _) => wrong(not("boolean")),
            (Text | TextOrNull, _) => wrong(not("string")),
            (Count, Some(Value::Number(number))) => {
                let number = number.as_f64().unwrap_or_default();
                if number.fract() != 0.0 {
                    wrong(not("int"));
                } else if number <= 0.0 {
                    wrong("Too small: expected number to be >0".into());
                }
            }
            (Count, _) => wrong(not("number")),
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
            (Named(shape), Some(Value::Object(names))) => {
                for (name, value) in names {
                    shape.check(Some(value), &option_in(path, name), issues);
                }
            }
            (Named(_), _) => wrong(not("record")),
            (Fields(fields) | Needs(_, fields), Some(Value::Object(given))) => {
                for (name, shape) in *fields {
                    let value = given.get(*name);
                    let needed = matches!(self, Needs(needed, _) if needed == name);
                    if value.is_some() || needed {
                        shape.check(value, &option_in(path, name), issues);
                    }
                }
                let known = |name: &str| fields.iter().any(|(field, _)| *field == name);
                issues.extend(unknown(given, known).map(|what| (path.into(), what)));
            }
            (Fields(_) | Needs(..), _) => wrong(not("object")),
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
