//! Checks a message against the original's schemas.
//!
//! The rules come from `generated/schema.json`, and this file applies them the way Paseo's
//! validator does. That includes `safeParseSkippingUnknownVariants`: when a newer version sends a
//! list item of an unknown kind, that item is skipped and the rest of the message is kept.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::codec::DecodeError;
use crate::generated::SCHEMA;
use crate::text::js_length;
use crate::{ClientFrame, DaemonFrame, TunnelReply};

/// A message that can be read on its own, rather than as part of another.
pub trait SchemaRoot {
    #[doc(hidden)]
    const ROOT: &'static str;
}

impl SchemaRoot for ClientFrame {
    const ROOT: &'static str = "ClientFrame";
}
impl SchemaRoot for DaemonFrame {
    const ROOT: &'static str = "DaemonFrame";
}
impl SchemaRoot for TunnelReply {
    const ROOT: &'static str = "TunnelReply";
}

/// One broken rule, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    path: Vec<Step>,
    pub message: String,
    /// The rule that broke is about which kinds or values are known.
    about_variant: bool,
    /// Nothing was there. That is malformed, not a newer kind, except inside a union's branches.
    missing: bool,
}

impl Issue {
    /// The value is of a kind this version does not know, rather than malformed.
    pub fn unknown_variant(&self) -> bool {
        self.about_variant && !self.missing
    }
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}", self.message, pointer(&self.path))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Step {
    Index(usize),
    Key(String),
}

fn pointer(path: &[Step]) -> String {
    path.iter()
        .map(|step| match step {
            Step::Index(index) => format!("/{index}"),
            Step::Key(key) => format!("/{}", key.replace('~', "~0").replace('/', "~1")),
        })
        .collect()
}

#[derive(Deserialize)]
struct Schema {
    roots: HashMap<String, usize>,
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Node {
    Str(Text),
    Num {
        #[serde(default)]
        int: bool,
        min: Option<f64>,
        max: Option<f64>,
        above: Option<f64>,
        below: Option<f64>,
    },
    Bool,
    Null,
    Any,
    Never,
    Lit {
        values: Vec<Value>,
    },
    Arr {
        item: usize,
        min: Option<usize>,
        max: Option<usize>,
    },
    Obj {
        fields: Vec<Field>,
        rest: Option<usize>,
        #[serde(default)]
        strict: bool,
        refine: Option<String>,
    },
    Rec {
        key: usize,
        value: usize,
    },
    Nullable {
        inner: usize,
    },
    Opt {
        inner: usize,
    },
    Union {
        options: Vec<usize>,
    },
    Tagged {
        tag: String,
        options: Vec<TagOption>,
    },
    Both {
        left: usize,
        right: usize,
    },
    Catch {
        inner: usize,
        // Here null is a value to fall back to, and leaving it out means dropping the field.
        #[serde(default, deserialize_with = "crate::wire::maybe_null::deserialize")]
        value: Option<Value>,
    },
    Special {
        name: Special,
        inner: usize,
        #[serde(default)]
        values: HashSet<String>,
    },
}

#[derive(Deserialize)]
struct Text {
    #[serde(default)]
    date: bool,
    min: Option<usize>,
    max: Option<usize>,
    #[serde(default)]
    trim: bool,
    #[serde(default)]
    re: Vec<Pattern>,
    #[serde(default)]
    url: bool,
    refine: Option<String>,
}

#[derive(Deserialize)]
struct Field {
    key: String,
    node: usize,
    #[serde(default)]
    optional: bool,
}

#[derive(Deserialize)]
struct TagOption {
    node: usize,
    values: Vec<Value>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Special {
    SkipInvalid,
    KnownCommands,
    TimelineItem,
    TimelineError,
}

#[derive(Deserialize)]
#[serde(try_from = "(String, String)")]
struct Pattern(Regex);

impl TryFrom<(String, String)> for Pattern {
    type Error = regex::Error;

    fn try_from((source, flags): (String, String)) -> Result<Self, regex::Error> {
        // JavaScript's \d is ASCII only, and it allows an escaped slash.
        let source = source.replace("\\d", "[0-9]").replace("\\/", "/");
        RegexBuilder::new(&source)
            .case_insensitive(flags.contains('i'))
            .build()
            .map(Pattern)
    }
}

static RULES: LazyLock<Schema> =
    LazyLock::new(|| serde_json::from_str(SCHEMA).expect("the generated schema is valid"));

static ISO_DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[0-9]{4}-[01][0-9]-[0-3][0-9]T[0-2][0-9]:[0-5][0-9](:[0-5][0-9](\.[0-9]+)?)?(Z|[+-][0-9]{2}:[0-9]{2})?$")
        .expect("the pattern is valid")
});

pub(crate) struct Checked {
    pub value: Value,
    pub skipped: Vec<String>,
}

/// Checks a value, applies the original's fixes to it, and skips list items of unknown kinds.
pub(crate) fn check(root: &str, mut value: Value) -> Result<Checked, DecodeError> {
    let root = RULES.roots[root];
    let first = Run::over(root, &value);
    if first.issues.is_empty() {
        first.changes.apply(&mut value);
        return Ok(Checked {
            value,
            skipped: Vec::new(),
        });
    }

    // Problems are grouped by the innermost list item that holds them. An item counts as an
    // unknown kind when any of its problems says so, because such an item often reports missing
    // fields as well.
    let mut groups: BTreeMap<Option<Vec<Step>>, bool> = BTreeMap::new();
    for issue in &first.issues {
        let item = issue
            .path
            .iter()
            .rposition(|step| matches!(step, Step::Index(_)));
        let item = item.map(|last| issue.path[..=last].to_vec());
        *groups.entry(item).or_default() |= issue.unknown_variant();
    }
    let unknown_variant = groups.values().all(|unknown| *unknown);
    let skippable = unknown_variant && !groups.contains_key(&None);
    let fail = |issues| {
        Err(DecodeError::Invalid {
            issues,
            unknown_variant,
        })
    };
    if !skippable {
        return fail(first.issues);
    }

    let mut skipped: Vec<Vec<Step>> = Vec::new();
    for path in groups.into_keys().flatten() {
        // The order puts an item straight before anything inside it.
        if skipped.last().is_none_or(|outer| !path.starts_with(outer)) {
            skipped.push(path);
        }
    }
    let removals = skipped.iter().map(|path| (path.clone(), None)).collect();
    Changes(removals).apply(&mut value);
    let second = Run::over(root, &value);
    if !second.issues.is_empty() {
        return fail(first.issues);
    }
    second.changes.apply(&mut value);
    Ok(Checked {
        value,
        skipped: skipped.iter().map(|path| pointer(path)).collect(),
    })
}

/// Edits found while checking. `None` removes the value.
#[derive(Default)]
struct Changes(Vec<(Vec<Step>, Option<Value>)>);

impl Changes {
    fn apply(self, value: &mut Value) {
        // Last first, so removing one list item never moves another that is still to be edited.
        for (path, new) in self.0.into_iter().rev() {
            let Some((last, parents)) = path.split_last() else {
                *value = new.unwrap_or_default();
                continue;
            };
            let mut parent = &mut *value;
            for step in parents {
                parent = match step {
                    Step::Index(index) => &mut parent[*index],
                    Step::Key(key) => &mut parent[key.as_str()],
                };
            }
            match (parent, last, new) {
                (Value::Array(items), Step::Index(index), Some(new)) => items[*index] = new,
                (Value::Array(items), Step::Index(index), None) => {
                    items.remove(*index);
                }
                (Value::Object(fields), Step::Key(key), Some(new)) => {
                    fields.insert(key.clone(), new);
                }
                (Value::Object(fields), Step::Key(key), None) => {
                    fields.shift_remove(key);
                }
                _ => unreachable!("changes follow the value they were found in"),
            }
        }
    }
}

#[derive(Default)]
struct Run {
    path: Vec<Step>,
    issues: Vec<Issue>,
    changes: Changes,
}

impl Run {
    fn over(node: usize, value: &Value) -> Run {
        let mut run = Run::default();
        run.visit(node, value);
        run
    }

    /// Checks a branch on its own, so its problems and edits can be thrown away.
    fn branch(&mut self, node: usize, value: &Value) -> Run {
        let mut run = Run {
            path: std::mem::take(&mut self.path),
            ..Run::default()
        };
        run.visit(node, value);
        self.path = std::mem::take(&mut run.path);
        run
    }

    fn adopt(&mut self, branch: Run) {
        self.issues.extend(branch.issues);
        self.changes.0.extend(branch.changes.0);
    }

    fn issue(&mut self, message: impl Into<String>, about_variant: bool) {
        let path = self.path.clone();
        self.issues.push(Issue {
            path,
            message: message.into(),
            about_variant,
            missing: false,
        });
    }

    fn missing(&mut self, key: &str, about_variant: bool) {
        let mut path = self.path.clone();
        path.push(Step::Key(key.to_owned()));
        self.issues.push(Issue {
            path,
            message: "missing value".into(),
            about_variant,
            missing: true,
        });
    }

    fn change(&mut self, new: Option<Value>) {
        self.changes.0.push((self.path.clone(), new));
    }

    fn at(&mut self, step: Step, node: usize, value: &Value) {
        self.path.push(step);
        self.visit(node, value);
        self.path.pop();
    }

    fn visit(&mut self, id: usize, value: &Value) {
        match &RULES.nodes[id] {
            Node::Any => {}
            Node::Never => self.issue("unexpected value", false),
            Node::Str(rules) => self.text(rules, value),
            Node::Num {
                int,
                min,
                max,
                above,
                below,
            } => {
                let Some(number) = value.as_f64() else {
                    return self.issue("expected a number", false);
                };
                if *int && (number.fract() != 0.0 || number.abs() > 9_007_199_254_740_991.0) {
                    return self.issue("expected a whole number", false);
                }
                let fits = min.is_none_or(|min| number >= min)
                    && max.is_none_or(|max| number <= max)
                    && above.is_none_or(|above| number > above)
                    && below.is_none_or(|below| number < below);
                if !fits {
                    self.issue("number out of range", false);
                } else if *int && !value.is_i64() {
                    // Such as 5.0, which JavaScript cannot tell from 5.
                    self.change(Some(Value::from(number as i64)));
                }
            }
            Node::Bool => {
                if !value.is_boolean() {
                    self.issue("expected true or false", false);
                }
            }
            Node::Null => {
                if !value.is_null() {
                    self.issue("expected null", false);
                }
            }
            Node::Lit { values } => {
                if !values.contains(value) {
                    self.issue("unknown value", true);
                }
            }
            Node::Arr { item, min, max } => {
                let Value::Array(items) = value else {
                    return self.issue("expected a list", false);
                };
                for (index, element) in items.iter().enumerate() {
                    self.at(Step::Index(index), *item, element);
                }
                if min.is_some_and(|min| items.len() < min) {
                    self.issue("list is too short", false);
                }
                if max.is_some_and(|max| items.len() > max) {
                    self.issue("list is too long", false);
                }
            }
            Node::Obj {
                fields,
                rest,
                strict,
                refine,
            } => {
                let Value::Object(object) = value else {
                    return self.issue("expected an object", false);
                };
                self.object(object, fields, *rest, *strict, refine.as_deref());
            }
            Node::Rec {
                key: name,
                value: inner,
            } => {
                let Value::Object(object) = value else {
                    return self.issue("expected an object", false);
                };
                for (key, element) in object {
                    if !Run::over(*name, &Value::from(key.as_str()))
                        .issues
                        .is_empty()
                    {
                        self.path.push(Step::Key(key.clone()));
                        self.issue("name is not allowed", false);
                        self.path.pop();
                    }
                    self.at(Step::Key(key.clone()), *inner, element);
                }
            }
            Node::Nullable { inner } => {
                if !value.is_null() {
                    self.visit(*inner, value);
                }
            }
            Node::Opt { inner } => self.visit(*inner, value),
            Node::Union { options } => self.union(options, value),
            Node::Tagged { tag, options } => {
                let Value::Object(object) = value else {
                    return self.issue("expected an object", false);
                };
                let found = object.get(tag);
                let option = found
                    .and_then(|found| options.iter().find(|option| option.values.contains(found)));
                match option {
                    Some(option) => self.visit(option.node, value),
                    None if found.is_none() => self.missing(tag, true),
                    None => {
                        self.path.push(Step::Key(tag.clone()));
                        self.issue(format!("unknown {tag}"), true);
                        self.path.pop();
                    }
                }
            }
            Node::Both { left, right } => {
                self.visit(*left, value);
                self.visit(*right, value);
            }
            Node::Catch {
                inner,
                value: fallback,
            } => {
                let branch = self.branch(*inner, value);
                if branch.issues.is_empty() {
                    self.adopt(branch);
                } else {
                    self.change(fallback.clone());
                }
            }
            Node::Special {
                name,
                inner,
                values,
            } => self.special(*name, *inner, values, value),
        }
    }

    fn text(&mut self, rules: &Text, value: &Value) {
        let Value::String(original) = value else {
            return self.issue("expected text", false);
        };
        let mut text = original.as_str();
        if rules.trim {
            text = js_trim(text);
            if text.len() != original.len() {
                self.change(Some(Value::from(text)));
            }
        }
        if rules.min.is_some_and(|min| js_length(text) < min) {
            self.issue("text is too short", false);
        }
        if rules.max.is_some_and(|max| js_length(text) > max) {
            self.issue("text is too long", false);
        }
        if !rules.re.iter().all(|pattern| pattern.0.is_match(text)) {
            self.issue("text has the wrong format", false);
        }
        if rules.url && url::Url::parse(js_trim(text)).is_err() {
            self.issue("expected a web address", false);
        }
        if rules.date && !ISO_DATE.is_match(text) {
            self.issue("expected a date", false);
        }
        let refused = rules.refine.as_deref().is_some_and(|rule| match rule {
            "http_url" => {
                !url::Url::parse(text).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
            }
            "not_known_open_type" => matches!(text, "agent" | "workspace" | "screen"),
            other => unreachable!("no rule named {other}"),
        });
        if refused {
            self.issue("text is not allowed here", false);
        }
    }

    fn object(
        &mut self,
        object: &Map<String, Value>,
        fields: &[Field],
        rest: Option<usize>,
        strict: bool,
        refine: Option<&str>,
    ) {
        let before = self.issues.len();
        for field in fields {
            match object.get(&field.key) {
                Some(value) => self.at(Step::Key(field.key.clone()), field.node, value),
                None if field.optional => {}
                None => self.missing(&field.key, names_a_variant(field.node)),
            }
        }
        let known = |key: &str| fields.iter().any(|field| field.key == key);
        if let Some(rest) = rest {
            for (key, value) in object.iter().filter(|(key, _)| !known(key)) {
                self.at(Step::Key(key.clone()), rest, value);
            }
        }
        if strict && object.keys().any(|key| !known(key)) {
            self.issue("unexpected field", false);
        }
        if self.issues.len() > before {
            return;
        }
        for rule in refine.unwrap_or_default().split_whitespace() {
            if !object_rule(rule, object) {
                self.issue(format!("fields do not fit together ({rule})"), false);
            }
        }
    }

    fn union(&mut self, options: &[usize], value: &Value) {
        let mut unknown = true;
        for option in options {
            let branch = self.branch(*option, value);
            if branch.issues.is_empty() {
                return self.adopt(branch);
            }
            unknown &= branch.issues.iter().any(|issue| issue.about_variant);
        }
        self.issue("fits none of the allowed forms", unknown);
    }

    fn special(&mut self, name: Special, inner: usize, known: &HashSet<String>, value: &Value) {
        match name {
            Special::SkipInvalid => {
                let (Value::Array(items), Node::Arr { item, .. }) = (value, &RULES.nodes[inner])
                else {
                    return self.change(Some(Value::Array(Vec::new())));
                };
                for (index, element) in items.iter().enumerate() {
                    self.path.push(Step::Index(index));
                    let branch = self.branch(*item, element);
                    if branch.issues.is_empty() {
                        self.adopt(branch);
                    } else {
                        self.change(None);
                    }
                    self.path.pop();
                }
            }
            Special::KnownCommands => {
                let before = self.issues.len();
                self.visit(inner, value);
                if self.issues.len() > before {
                    return;
                }
                let mut seen = HashSet::new();
                let names: Vec<&str> = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                let kept: Vec<&str> = names
                    .iter()
                    .copied()
                    .filter(|name| known.contains(*name) && seen.insert(*name))
                    .collect();
                if kept.is_empty() {
                    self.issue("needs at least one known command", false);
                } else if kept.len() < names.len() {
                    self.change(Some(Value::from(kept)));
                }
            }
            Special::TimelineItem | Special::TimelineError => {
                let (kinds, fallback): (&[&str], _) = match name {
                    Special::TimelineItem => (&["review", "comment"], "comment"),
                    _ => (&["not_found", "forbidden", "unknown"], "unknown"),
                };
                let mut fixed = match value {
                    Value::Object(object) => object.clone(),
                    _ if name == Special::TimelineItem => return self.visit(inner, value),
                    _ => Map::new(),
                };
                if fixed
                    .get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| kinds.contains(&kind))
                {
                    return self.visit(inner, value);
                }
                fixed.insert("kind".into(), fallback.into());
                let fixed = Value::Object(fixed);
                self.change(Some(fixed.clone()));
                self.visit(inner, &fixed);
            }
        }
    }
}

/// Whether leaving this value out counts as an unknown kind to the original's validator.
fn names_a_variant(id: usize) -> bool {
    match &RULES.nodes[id] {
        Node::Lit { .. } => true,
        Node::Nullable { inner } | Node::Opt { inner } => names_a_variant(*inner),
        Node::Union { options } => options.iter().all(|option| names_a_variant(*option)),
        _ => false,
    }
}

fn object_rule(rule: &str, object: &Map<String, Value>) -> bool {
    let text = |key: &str| object.get(key).and_then(Value::as_str);
    match rule {
        "text_or_url" => {
            let filled = |key| text(key).is_some_and(|text| !text.is_empty());
            filled("text") != filled("url")
        }
        "range_or_script" => object.contains_key("range") || object.contains_key("portScript"),
        "tcp_port_range" => {
            let Some(range) = text("range").map(js_trim).filter(|range| !range.is_empty()) else {
                return true;
            };
            let Some((start, end)) = range.split_once('-') else {
                return false;
            };
            let port = |text: &str| {
                text.parse::<u32>()
                    .ok()
                    .filter(|port| (1..=65535).contains(port))
            };
            matches!((port(start), port(end)), (Some(start), Some(end)) if start <= end)
        }
        other => unreachable!("no rule named {other}"),
    }
}

/// Trims what JavaScript's `trim` does, which adds the byte order mark and leaves out U+0085.
fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}
