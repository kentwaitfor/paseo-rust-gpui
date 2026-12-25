//! Compares settings with what they have to look like, and says what is wrong in Paseo's words.
//! The messages name settings but never repeat a value, because some of them are secret.

use std::fmt::{self, Write};

use serde_json::{Map, Value};
use url::Url;

/// The largest whole number that JavaScript can count to.
const MOST: f64 = 9_007_199_254_740_991.0;

/// What a setting can be.
pub enum Shape {
    Any,
    Switch,
    Text,
    /// Text that is not empty.
    Filled,
    /// The same, and spaces around it do not count.
    Trimmed,
    /// The pattern as Paseo names it, and a function that knows it.
    Like(&'static str, fn(&str) -> bool),
    OneOf(&'static [&'static str]),
    Address,
    /// Only this number.
    Only(u32),
    Number,
    Whole,
    /// A whole number above zero, and not above this one.
    Count(f64),
    List(&'static Shape),
    /// A list that is not empty.
    Some(&'static Shape),
    /// `true` instead of a list with everything.
    AllOr(&'static Shape),
    OrNull(&'static Shape),
    /// Names that the user chooses, which have to be like this one, and what each has.
    Named(&'static Shape, &'static Shape),
    /// Fields with these names. Any other one is a mistake.
    Group(&'static [Field]),
    /// The same, but other fields do not matter.
    Open(&'static [Field]),
    /// What is in the field with the first name decides about the others.
    Kinds(&'static str, &'static [(&'static str, Shape)]),
    /// Something that must also be right as a whole. It says what is wrong then.
    With(&'static Shape, fn(&Value, &mut Mistakes)),
}

pub struct Field {
    pub name: &'static str,
    pub shape: Shape,
    pub is_needed: bool,
}

pub const fn field(name: &'static str, shape: Shape) -> Field {
    Field {
        name,
        shape,
        is_needed: false,
    }
}

pub const fn needed(name: &'static str, shape: Shape) -> Field {
    Field {
        name,
        shape,
        is_needed: true,
    }
}

/// What is wrong, one line for each mistake.
#[derive(Debug, Default)]
pub struct Mistakes {
    path: Vec<String>,
    text: String,
    /// How many settings are something else altogether, such as text instead of a list.
    strange: usize,
}

impl fmt::Display for Mistakes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for Mistakes {}

impl Mistakes {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn add(&mut self, message: impl fmt::Display) {
        let path = self.path.join(".");
        let written = write!(self.text, "\n  - {path}: {message}");
        written.expect("text can be added to text");
    }

    /// Whatever `find` adds is about the setting `name` of this one.
    pub fn within(&mut self, name: impl Into<String>, find: impl FnOnce(&mut Self)) {
        self.path.push(name.into());
        find(self);
        self.path.pop();
    }

    /// Something that could not be read at all.
    fn refuse(&mut self, message: impl fmt::Display) {
        self.strange += 1;
        self.add(message);
    }

    fn expected(&mut self, what: &str, found: Option<&Value>) {
        let found = found.map_or("undefined", |found| match found {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        });
        self.refuse(format_args!(
            "Invalid input: expected {what}, received {found}"
        ));
    }
}

impl Shape {
    /// `None` is a setting that is needed and not there.
    pub fn check(&self, found: Option<&Value>, mistakes: &mut Mistakes) {
        self.check_kind(found, mistakes);
        // Paseo says this also where empty text should have been a list, and the other way around.
        if matches!(self, Self::Filled | Self::Trimmed | Self::Some(_)) {
            match found {
                Some(Value::String(text))
                    if text.is_empty()
                        || matches!(self, Self::Trimmed) && text.trim().is_empty() =>
                {
                    mistakes.add("Too small: expected string to have >=1 characters");
                }
                Some(Value::Array(items)) if items.is_empty() => {
                    mistakes.add("Too small: expected array to have >=1 items");
                }
                _ => {}
            }
        }
    }

    fn check_kind(&self, found: Option<&Value>, mistakes: &mut Mistakes) {
        match self {
            Self::Any => {}
            Self::Switch if found.is_some_and(Value::is_boolean) => {}
            Self::Switch => mistakes.expected("boolean", found),
            Self::Text | Self::Filled | Self::Trimmed | Self::Like(..) | Self::Address => {
                match found.and_then(Value::as_str) {
                    Some(text) => self.check_text(text, mistakes),
                    None => mistakes.expected("string", found),
                }
            }
            Self::OneOf(known) => {
                let text = found.and_then(Value::as_str);
                if !text.is_some_and(|text| known.contains(&text)) {
                    let known = quoted(known, '"', "|");
                    mistakes.refuse(format_args!("Invalid option: expected one of {known}"));
                }
            }
            Self::Only(number) => {
                if found.and_then(Value::as_f64) != Some(f64::from(*number)) {
                    mistakes.refuse(format_args!("Invalid input: expected {number}"));
                }
            }
            Self::Number | Self::Whole | Self::Count(_) => match found.and_then(Value::as_f64) {
                Some(number) => self.check_number(number, mistakes),
                None => mistakes.expected("number", found),
            },
            Self::List(each) | Self::Some(each) => {
                let Some(Value::Array(items)) = found else {
                    return mistakes.expected("array", found);
                };
                for (place, item) in items.iter().enumerate() {
                    mistakes.within(place.to_string(), |mistakes| {
                        each.check(Some(item), mistakes);
                    });
                }
            }
            Self::AllOr(list) => {
                let mut inner = Mistakes::default();
                list.check(found, &mut inner);
                if found != Some(&Value::Bool(true)) && !inner.is_empty() {
                    mistakes.refuse("Invalid input");
                }
            }
            Self::OrNull(_) if found.is_some_and(Value::is_null) => {}
            Self::OrNull(shape) => shape.check(found, mistakes),
            Self::Named(name, each) => {
                let Some(Value::Object(all)) = found else {
                    return mistakes.expected("record", found);
                };
                for (key, value) in all {
                    let mut wrong = Mistakes::default();
                    name.check(Some(&Value::from(key.as_str())), &mut wrong);
                    mistakes.within(key.as_str(), |mistakes| {
                        if wrong.is_empty() {
                            each.check(Some(value), mistakes);
                        } else {
                            mistakes.refuse("Invalid key in record");
                        }
                    });
                }
            }
            Self::Group(fields) | Self::Open(fields) => {
                let Some(Value::Object(group)) = found else {
                    return mistakes.expected("object", found);
                };
                check_fields(fields, group, mistakes);
                if matches!(self, Self::Group(_)) {
                    refuse_others(fields, group, mistakes);
                }
            }
            Self::Kinds(name, kinds) => {
                let Some(Value::Object(group)) = found else {
                    return mistakes.expected("object", found);
                };
                let kind = group.get(*name).and_then(Value::as_str);
                match kinds.iter().find(|(known, _)| Some(*known) == kind) {
                    Some((_, shape)) => shape.check(found, mistakes),
                    None => {
                        let known: Vec<_> = kinds.iter().map(|(known, _)| *known).collect();
                        let known = quoted(&known, '\'', " | ");
                        mistakes.within(*name, |mistakes| {
                            mistakes.refuse(format_args!(
                                "Invalid discriminator value. Expected {known}"
                            ));
                        });
                    }
                }
            }
            Self::With(shape, rule) => {
                let before = mistakes.strange;
                shape.check(found, mistakes);
                if let Some(found) = found.filter(|_| mistakes.strange == before) {
                    rule(found, mistakes);
                }
            }
        }
    }

    fn check_text(&self, text: &str, mistakes: &mut Mistakes) {
        match self {
            Self::Like(pattern, is_like) if !is_like(text) => {
                mistakes.add(format_args!("Invalid string: must match pattern {pattern}"));
            }
            Self::Address if Url::parse(text).is_err() => mistakes.add("Invalid URL"),
            _ => {}
        }
    }

    fn check_number(&self, number: f64, mistakes: &mut Mistakes) {
        if matches!(self, Self::Number) {
            return;
        }
        if number.fract() != 0.0 {
            return mistakes.refuse("Invalid input: expected int, received number");
        }
        if number > MOST {
            mistakes.add(format_args!("Too big: expected int to be <={MOST}"));
        } else if number < -MOST {
            mistakes.add(format_args!("Too small: expected int to be >=-{MOST}"));
        }
        if let Self::Count(most) = self {
            if number <= 0.0 {
                mistakes.add("Too small: expected number to be >0");
            }
            if number > *most {
                mistakes.add(format_args!("Too big: expected number to be <={most}"));
            }
        }
    }
}

fn check_fields(fields: &[Field], group: &Map<String, Value>, mistakes: &mut Mistakes) {
    for field in fields {
        let found = group.get(field.name);
        if found.is_some() || field.is_needed {
            mistakes.within(field.name, |mistakes| field.shape.check(found, mistakes));
        }
    }
}

fn refuse_others(fields: &[Field], group: &Map<String, Value>, mistakes: &mut Mistakes) {
    let names = group.keys().map(String::as_str);
    let others: Vec<_> = names
        .filter(|name| fields.iter().all(|field| field.name != *name))
        .collect();
    let what = match others.len() {
        0 => return,
        1 => "key",
        _ => "keys",
    };
    let others = quoted(&others, '"', ", ");
    mistakes.add(format_args!("Unrecognized {what}: {others}"));
}

fn quoted(names: &[&str], quote: char, between: &str) -> String {
    let names = names.iter().map(|name| format!("{quote}{name}{quote}"));
    names.collect::<Vec<_>>().join(between)
}
