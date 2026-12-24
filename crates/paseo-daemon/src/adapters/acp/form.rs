//! Forms that a program asks the user to fill in, shown as questions. Adapted from Paseo.

use std::collections::{HashMap, HashSet};

use paseo_core::agents::Answer;
use serde_json::{Map, Value, json};

/// The value of a choice that stands for the user's own words, and the end of the name of the
/// field that takes them.
const OTHER: &str = "other";
const LONGEST_HEADER: usize = 48;
const LONGEST_TITLE: usize = 120;

/// A form that the user can fill in.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub title: String,
    pub message: Option<String>,
    /// In the form that clients show.
    pub questions: Vec<Value>,
    fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq)]
struct Field {
    key: String,
    /// Clients name each answer after the question's header.
    header: String,
    required: bool,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    One {
        choices: Vec<Choice>,
        usual: Option<String>,
        other: Option<Other>,
    },
    Many {
        choices: Vec<Choice>,
        usual: Vec<String>,
        other: Option<Other>,
        /// The label of the choice that stands for no choice.
        none: Option<String>,
        least: f64,
    },
    YesNo {
        usual: Option<bool>,
    },
    Text {
        usual: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
struct Choice {
    value: String,
    /// Unique in its question, because the answer names it.
    label: String,
    description: Option<String>,
}

/// The field for the user's own words beside some choices.
#[derive(Debug, Clone, PartialEq)]
struct Other {
    key: String,
    /// The program also wants to hear that the user chose it.
    named: bool,
    hint: Option<String>,
}

/// Parts of the answer. `None` if the user's answer does not fit.
type Filled = Option<Vec<(String, Value)>>;

impl Form {
    /// `None` if the form has something that cannot be shown as a question.
    pub fn read(params: &Value) -> Option<Self> {
        let schema = &params["requestedSchema"];
        let is_object =
            schema.is_object() && schema.get("type").is_none_or(|kind| kind == "object");
        if params["mode"] != "form" || !is_object {
            return None;
        }
        let properties = schema["properties"].as_object()?;
        let required = schema["required"].as_array().into_iter().flatten();
        let required: HashSet<_> = required.filter_map(Value::as_str).collect();
        let mut others = others(properties, &required);
        let taken: HashSet<_> = others.values().map(|other| other.key.clone()).collect();
        let shown: Vec<_> = properties
            .iter()
            .filter(|(key, _)| !taken.contains(*key))
            .collect();

        let mut headers = HashSet::new();
        let mut fields = vec![];
        let mut questions = vec![];
        for (at, (key, schema)) in shown.iter().enumerate() {
            let usual = match shown.len() {
                1 => "Question".to_owned(),
                _ => format!("Question {}", at + 1),
            };
            let (header, text) = words(key, schema, usual);
            let field = Field {
                header: unique(header, &mut headers),
                required: required.contains(&***key),
                kind: Kind::read(schema, others.remove(*key), required.contains(&***key))?,
                key: (*key).clone(),
            };
            questions.push(field.question(&text));
            fields.push(field);
        }
        let first = questions.first()?;
        let title = filled(&schema["title"]);
        let message = filled(&params["message"]);
        let title = match (&title, &message) {
            (Some(title), _) => title.clone(),
            (None, _) if questions.len() == 1 => {
                let text = first["question"].as_str().unwrap_or_default();
                text.lines().next().unwrap_or_default().trim().to_owned()
            }
            (None, Some(message)) => message.clone(),
            (None, None) => format!("Questions ({})", questions.len()),
        };
        // Clients send the form in this case, so the button is named for that.
        let is_optional = |one: &Value| one["options"] == json!([]) && one["allowEmpty"] == true;
        if questions.iter().all(is_optional) {
            for question in &mut questions {
                question["dismissLabel"] = "Skip".into();
            }
        }
        Some(Self {
            title: title.chars().take(LONGEST_TITLE).collect(),
            message,
            questions,
            fields,
        })
    }

    /// What the program hears.
    pub fn reply(&self, answer: &Answer) -> Value {
        let Answer::Allow { updated_input, .. } = answer else {
            return declined();
        };
        let answers = updated_input
            .as_ref()
            .and_then(|input| input.get("answers"));
        let mut content = Map::new();
        for field in &self.fields {
            let answer = answers.and_then(|answers| answers.get(&field.header)?.as_str());
            match field.fill(answer.unwrap_or_default()) {
                Some(parts) => content.extend(parts),
                None => return declined(),
            }
        }
        json!({ "action": "accept", "content": content })
    }
}

pub fn declined() -> Value {
    json!({ "action": "decline" })
}

pub fn canceled() -> Value {
    json!({ "action": "cancel" })
}

impl Kind {
    fn read(schema: &Value, other: Option<Other>, required: bool) -> Option<Self> {
        let mut choices = match schema["type"].as_str()? {
            "boolean" => {
                let usual = schema["default"].as_bool();
                return Some(Self::YesNo { usual });
            }
            "string" if is_text(schema) => {
                let usual = schema["default"].as_str().map(str::to_owned);
                return Some(Self::Text { usual });
            }
            _ => choices(schema)?,
        };
        if other.is_some() {
            choices.retain(|choice| choice.value != OTHER);
        }
        let is_many = schema["type"] == "array";
        make_unique(&mut choices, is_many);
        let is_known = |value: &str| choices.iter().any(|choice| choice.value == value);
        if !is_many {
            let usual = schema["default"].as_str().filter(|value| is_known(value));
            return Some(Self::One {
                usual: usual.map(str::to_owned),
                choices,
                other,
            });
        }
        let mut usual: Vec<String> = vec![];
        for value in schema["default"].as_array().into_iter().flatten() {
            if let Some(value) = value.as_str().filter(|value| is_known(value))
                && !usual.iter().any(|known| known == value)
            {
                usual.push(value.into());
            }
        }
        let least = least(schema);
        // Clients only send no choice at all beside a field for text.
        let none = (other.is_none() && !required && least == 0.0).then(|| {
            let is_taken = choices.iter().any(|choice| choice.label == "None");
            if is_taken { "No selection" } else { "None" }.to_owned()
        });
        Some(Self::Many {
            choices,
            usual,
            other,
            none,
            least,
        })
    }
}

impl Field {
    fn question(&self, text: &str) -> Value {
        let option = |label: &str, description: Option<&str>, is_usual: bool| {
            let mut option = json!({ "label": label });
            let description = match (description, is_usual) {
                (Some(text), true) => Some(format!("{text} (Default)")),
                (None, true) => Some("Default".into()),
                (text, false) => text.map(str::to_owned),
            };
            if let Some(description) = description {
                option["description"] = description.into();
            }
            option
        };
        let listed = |choices: &[Choice], usual: &[String]| -> Vec<Value> {
            let choices = choices.iter().map(|one| {
                let is_usual = usual.contains(&one.value);
                option(&one.label, one.description.as_deref(), is_usual)
            });
            choices.collect()
        };
        let mut other = None;
        let (options, allows_other, allows_none) = match &self.kind {
            Kind::One {
                choices,
                usual,
                other: own,
            } => {
                other = own.as_ref();
                let options = listed(choices, usual.as_slice());
                (options, own.is_some(), usual.is_some())
            }
            Kind::Many {
                choices,
                usual,
                other: own,
                none,
                ..
            } => {
                other = own.as_ref();
                let mut options = listed(choices, usual);
                options.extend(none.iter().map(|none| option(none, None, false)));
                (options, own.is_some(), !usual.is_empty())
            }
            Kind::YesNo { usual } => {
                let options = [("Yes", true), ("No", false)];
                let options = options.map(|(label, on)| option(label, None, *usual == Some(on)));
                (options.into(), false, false)
            }
            Kind::Text { usual } => {
                let usual = usual.as_ref().filter(|text| !text.is_empty());
                let options: Vec<_> = usual.iter().map(|text| option(text, None, true)).collect();
                (options, true, usual.is_some() || !self.required)
            }
        };
        let mut question = json!({
            "id": self.key,
            "header": self.header,
            "question": text,
            "options": options,
            "multiSelect": matches!(self.kind, Kind::Many { .. }),
            "allowOther": allows_other,
            "allowEmpty": allows_none,
        });
        if let Some(hint) = other.and_then(|other| other.hint.as_ref()) {
            question["placeholder"] = hint.as_str().into();
        }
        question
    }

    fn fill(&self, answer: &str) -> Filled {
        let own = |value: Value| Some(vec![(self.key.clone(), value)]);
        let empty = |usual: Option<Value>, required: bool| match usual {
            Some(usual) => own(usual),
            None => (!required).then(Vec::new),
        };
        let text = answer.trim();
        match &self.kind {
            Kind::One {
                choices,
                usual,
                other,
            } => {
                if text.is_empty() {
                    return empty(usual.clone().map(Into::into), self.required);
                }
                if let Some(choice) = choices.iter().find(|choice| choice.label == text) {
                    return own(choice.value.clone().into());
                }
                let other = other.as_ref()?;
                let named = other.named.then(|| (self.key.clone(), OTHER.into()));
                let words = (other.key.clone(), text.into());
                Some(named.into_iter().chain([words]).collect())
            }
            Kind::Many {
                choices,
                usual,
                other,
                none,
                least,
            } => {
                if text.is_empty() {
                    let usual = Some(usual).filter(|usual| !usual.is_empty());
                    let usual = usual.map(|usual| json!(usual));
                    return empty(usual, self.required || *least > 0.0);
                }
                let (mut values, words) = split(text, choices, none.as_deref());
                let is_enough = |values: &[String]| values.len() as f64 >= *least;
                let Some(words) = words else {
                    let is_missing = values.is_empty() && self.required;
                    if is_missing || !is_enough(&values) {
                        return None;
                    }
                    return own(json!(values));
                };
                let other = other.as_ref()?;
                if other.named {
                    values.push(OTHER.into());
                    if !is_enough(&values) {
                        return None;
                    }
                }
                let chosen = (!values.is_empty()).then(|| (self.key.clone(), json!(values)));
                let words = (other.key.clone(), words.into());
                Some(chosen.into_iter().chain([words]).collect())
            }
            Kind::YesNo { usual } => match text {
                "" => empty(usual.map(Into::into), self.required),
                "Yes" => own(true.into()),
                "No" => own(false.into()),
                _ => None,
            },
            Kind::Text { usual } if text.is_empty() => {
                empty(usual.clone().map(Into::into), self.required)
            }
            Kind::Text { .. } => own(answer.into()),
        }
    }
}

/// Clients send several choices as their labels, and then the user's own words, all with `, `
/// between them.
fn split(answer: &str, choices: &[Choice], none: Option<&str>) -> (Vec<String>, Option<String>) {
    let choices = choices.iter();
    let choices = choices.map(|choice| (&*choice.label, Some(&choice.value)));
    let mut labels: Vec<_> = choices.chain(none.map(|none| (none, None))).collect();
    // "A" must not take away the beginning of "A,B".
    labels.sort_by_key(|(label, _)| std::cmp::Reverse(label.len()));
    let mut values = vec![];
    let mut left = answer;
    while !left.is_empty() {
        let found = labels.iter().enumerate().find_map(|(at, (label, _))| {
            let rest = left.strip_prefix(label)?;
            let rest = if rest.is_empty() {
                rest
            } else {
                rest.strip_prefix(", ")?
            };
            Some((at, rest))
        });
        let Some((at, rest)) = found else {
            return (values, Some(left.into()));
        };
        values.extend(labels.remove(at).1.cloned());
        left = rest;
    }
    (values, None)
}

/// The fields for the user's own words, by the field with the choices that they belong to.
fn others(properties: &Map<String, Value>, required: &HashSet<&str>) -> HashMap<String, Other> {
    let mut others = HashMap::new();
    for (key, schema) in properties {
        let other_key = format!("{key}_{OTHER}");
        let other = properties.get(&other_key);
        let other = other.filter(|other| other["type"] == "string" && is_text(other));
        let (Some(choices), Some(other)) = (choices(schema), other) else {
            continue;
        };
        let named = choices.iter().any(|choice| choice.value == OTHER);
        // The program needs one of its own choices, so the user's words are a question of their
        // own.
        let needs_choice = required.contains(&**key) || least(schema) > 0.0;
        if required.contains(&*other_key) || (needs_choice && !named) {
            continue;
        }
        let other = Other {
            key: other_key,
            named,
            hint: filled(&other["description"]),
        };
        others.insert(key.clone(), other);
    }
    others
}

fn is_text(schema: &Value) -> bool {
    ["oneOf", "enum", "anyOf"]
        .iter()
        .all(|name| schema[name].is_null())
}

/// `None` if there are none, or if they are wrong.
fn choices(schema: &Value) -> Option<Vec<Choice>> {
    let (of, names) = match schema["type"].as_str()? {
        "string" => (schema, &["oneOf", "enum"][..]),
        "array" => (&schema["items"], &["anyOf", "oneOf", "enum"][..]),
        _ => return None,
    };
    let name = names.iter().find(|name| !of[**name].is_null())?;
    let choice = |one: &Value| {
        if *name == "enum" {
            let value = one.as_str()?.to_owned();
            return Some(Choice {
                label: value.clone(),
                value,
                description: None,
            });
        }
        let value = one["const"].as_str()?.to_owned();
        let title = &one["title"];
        (title.is_null() || title.is_string()).then(|| Choice {
            label: filled(title).unwrap_or_else(|| value.clone()),
            value,
            description: filled(&one["description"]),
        })
    };
    let choices = of[*name].as_array().filter(|all| !all.is_empty())?;
    choices.iter().map(choice).collect()
}

/// How many choices the program needs.
fn least(schema: &Value) -> f64 {
    let least = schema["minItems"].as_f64().filter(|least| *least > 0.0);
    least.filter(|_| schema["type"] == "array").unwrap_or(0.0)
}

fn make_unique(choices: &mut [Choice], is_many: bool) {
    // This separates several choices in an answer.
    let safe = |text: &str| -> String {
        if !is_many {
            return text.into();
        }
        let mut parts = text.split(',');
        let first = parts.next().unwrap_or_default().to_owned();
        parts.fold(first, |text, part| text + "," + part.trim_start())
    };
    let mut used = HashSet::new();
    for (at, choice) in choices.iter_mut().enumerate() {
        let mut label = safe(&choice.label);
        if used.contains(&label) {
            label = format!("{label} ({})", safe(&choice.value));
        }
        let mut number = at + 1;
        while used.contains(&label) {
            label = format!("{label} {number}");
            number += 1;
        }
        used.insert(label.clone());
        choice.label = label;
    }
}

fn unique(header: String, used: &mut HashSet<String>) -> String {
    let numbered = (2..).map(|number| format!("{header} ({number})"));
    let mut all = std::iter::once(header.clone()).chain(numbered);
    let free = all.find(|one| !used.contains(one)).unwrap_or_default();
    used.insert(free.clone());
    free
}

/// A short header and the question itself.
fn words(key: &str, schema: &Value, usual: String) -> (String, String) {
    let is_short =
        |text: &str| text.encode_utf16().count() <= LONGEST_HEADER && !text.contains('\n');
    match (filled(&schema["title"]), filled(&schema["description"])) {
        (Some(title), Some(text)) if title == text => (usual, title),
        (Some(title), Some(text)) if is_short(&title) => (title, text),
        (Some(title), Some(text)) => (usual, format!("{title}\n\n{text}")),
        (Some(text), None) | (None, Some(text)) => (usual, text),
        (None, None) if is_short(key) => (key.into(), key.into()),
        (None, None) => (usual, key.into()),
    }
}

/// The text without the space around it, if there is any.
fn filled(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(properties: Value, required: &[&str]) -> Option<Form> {
        Form::read(&json!({
            "mode": "form",
            "message": "The agent has a question.",
            "requestedSchema": {
                "type": "object", "properties": properties, "required": required,
            },
        }))
    }

    /// What the program hears if the user gives these answers.
    fn reply(form: &Form, answers: Value) -> Value {
        let input = json!({ "answers": answers });
        let mut reply = form.reply(&Answer::Allow {
            selected_action_id: None,
            updated_input: input.as_object().cloned(),
            updated_permissions: None,
        });
        match reply["action"] == "accept" {
            true => reply["content"].take(),
            false => reply,
        }
    }

    fn labels(form: &Form, question: usize) -> Vec<&str> {
        let options = form.questions[question]["options"].as_array().unwrap();
        options
            .iter()
            .map(|one| one["label"].as_str().unwrap())
            .collect()
    }

    fn titled(choices: &[(&str, &str)]) -> Value {
        let choices = choices.iter();
        choices
            .map(|(value, title)| json!({ "const": value, "title": title }))
            .collect()
    }

    #[test]
    fn a_choice_can_have_a_field_for_other_words() {
        let hint = "Optional free-form answer to: Pick a color:";
        let form = read(
            json!({
                "q1": {
                    "type": "string", "title": "Pick a color:",
                    "oneOf": titled(&[("1", "(Recommended) Red"), ("2", "Blue")]),
                },
                "q1_other": { "type": "string", "title": "Other", "description": hint },
            }),
            &[],
        );
        let form = form.unwrap();
        assert_eq!(form.title, "Pick a color:");
        assert_eq!(form.message.as_deref(), Some("The agent has a question."));
        let question = json!([{
            "id": "q1", "header": "Question", "question": "Pick a color:",
            "options": [{ "label": "(Recommended) Red" }, { "label": "Blue" }],
            "multiSelect": false, "allowOther": true, "allowEmpty": false, "placeholder": hint,
        }]);
        assert_eq!(json!(form.questions), question);
        assert_eq!(
            reply(&form, json!({ "Question": "Blue" })),
            json!({ "q1": "2" })
        );
        let green = reply(&form, json!({ "Question": "Green" }));
        assert_eq!(green, json!({ "q1_other": "Green" }));
        assert_eq!(form.reply(&Answer::too_late("no")), declined());
    }

    #[test]
    fn other_words_can_be_a_choice_of_the_program_too() {
        let choices = titled(&[("0", "Web"), ("1", "iOS"), ("other", "Other answer")]);
        let form = read(
            json!({
                "a": { "type": "string", "title": "A", "description": "One?", "oneOf": choices },
                "a_other": { "type": "string" },
                "b": {
                    "type": "array", "title": "B", "description": "Some?", "minItems": 1,
                    "items": { "anyOf": choices },
                },
                "b_other": { "type": "string" },
            }),
            &["a", "b"],
        );
        let form = form.unwrap();
        assert_eq!(
            (labels(&form, 0), labels(&form, 1)),
            (vec!["Web", "iOS"], vec!["Web", "iOS"])
        );
        let known = reply(&form, json!({ "A": "iOS", "B": "Web, iOS" }));
        assert_eq!(known, json!({ "a": "1", "b": ["0", "1"] }));
        let own = reply(&form, json!({ "A": "Mac", "B": "Web, Android" }));
        let want = json!({
            "a": "other", "a_other": "Mac", "b": ["0", "other"], "b_other": "Android",
        });
        assert_eq!(own, want);
        assert_eq!(reply(&form, json!({ "A": "Web" })), declined());
    }

    #[test]
    fn choices_come_in_every_form() {
        let ab = titled(&[("a", "Alpha"), ("b", "Beta")]);
        let form = read(
            json!({
                "size": { "type": "string", "enum": ["S", "M"] },
                "any": { "type": "array", "items": { "anyOf": ab } },
                "one": { "type": "array", "items": { "oneOf": ab } },
                "flags": { "type": "array", "items": { "enum": ["fast", "strict"] } },
            }),
            &[],
        );
        let answers = json!({ "size": "M", "any": "Alpha, Beta", "one": "Beta", "flags": "None" });
        let want = json!({ "size": "M", "any": ["a", "b"], "one": ["b"], "flags": [] });
        assert_eq!(reply(&form.unwrap(), answers), want);
        for wrong in [
            json!({ "type": "string", "anyOf": ab }),
            json!({ "type": "string", "oneOf": [{ "title": "x" }] }),
            json!({ "type": "array" }),
            json!({ "type": "number" }),
            json!(1),
        ] {
            assert_eq!(read(json!({ "a": wrong }), &[]), None);
        }
        assert_eq!(read(json!({}), &[]), None);
    }

    #[test]
    fn labels_can_be_told_apart() {
        let choices = titled(&[("ab", "A, B"), ("a", "A"), ("b", "B")]);
        let form = read(
            json!({
                "t": { "type": "array", "title": "T", "items": { "anyOf": choices } },
                "t_other": { "type": "string" },
            }),
            &[],
        );
        let form = form.unwrap();
        assert_eq!(labels(&form, 0), ["A,B", "A", "B"]);
        for (answer, want) in [
            ("A, B", json!({ "t": ["a", "b"] })),
            ("A,B", json!({ "t": ["ab"] })),
            (
                "A,B, Teal, Navy",
                json!({ "t": ["ab"], "t_other": "Teal, Navy" }),
            ),
            ("Teal, Navy", json!({ "t_other": "Teal, Navy" })),
        ] {
            assert_eq!(reply(&form, json!({ "Question": answer })), want);
        }

        let same = titled(&[("1", "Same"), ("2", "Same"), ("2", "Same")]);
        let form = read(json!({ "p": { "type": "string", "oneOf": same } }), &[]).unwrap();
        assert_eq!(labels(&form, 0), ["Same", "Same (2)", "Same (2) 3"]);
        assert_eq!(
            reply(&form, json!({ "p": "Same (2)" })),
            json!({ "p": "2" })
        );

        let none = json!({ "type": "array", "items": { "enum": ["None", "Docs"] } });
        let form = read(json!({ "e": none }), &[]).unwrap();
        assert_eq!(labels(&form, 0), ["None", "Docs", "No selection"]);
        assert_eq!(
            reply(&form, json!({ "e": "No selection" })),
            json!({ "e": [] })
        );
        assert_eq!(
            reply(&form, json!({ "e": "None" })),
            json!({ "e": ["None"] })
        );
    }

    #[test]
    fn headers_are_short_and_unique() {
        let long = "Which deployment strategy should we use for the upcoming migration?";
        let text = |title: &str, more: &str| json!({ "type": "string", "title": title, "description": more });
        let form = read(
            json!({
                "1st": text(long, "Choose."), "2nd": text("Scope", "First"),
                "3rd": text("Scope", "Second"), "4th": text("Same", "Same"),
            }),
            &["1st"],
        );
        let form = form.unwrap();
        let of = |name: &str| {
            form.questions
                .iter()
                .map(|one| one[name].clone())
                .collect::<Value>()
        };
        assert_eq!(
            of("header"),
            json!(["Question 1", "Scope", "Scope (2)", "Question 4"])
        );
        assert_eq!(of("question")[0], format!("{long}\n\nChoose."));
        assert_eq!(of("allowEmpty"), json!([false, true, true, true]));
        assert_eq!(form.title, "The agent has a question.");
        assert_eq!(form.questions[0].get("dismissLabel"), None);
        let form = read(json!({ "note": { "type": "string" } }), &[]).unwrap();
        assert_eq!(form.questions[0]["dismissLabel"], "Skip");
        assert_eq!(reply(&form, json!({ "note": "" })), json!({}));
    }

    #[test]
    fn an_empty_answer_means_the_usual_one() {
        let choices = json!([
            { "const": "dev", "title": "Dev" },
            { "const": "prod", "title": "Prod", "description": "Live" },
        ]);
        let form = read(
            json!({
                "env": { "type": "string", "default": "prod", "oneOf": choices },
                "all": { "type": "array", "default": ["dev", "x"], "items": { "anyOf": choices } },
                "dry": { "type": "boolean", "default": true },
                "tag": { "type": "string", "default": "v1" },
            }),
            &["env", "all", "dry", "tag"],
        );
        let form = form.unwrap();
        assert_eq!(
            form.questions[0]["options"][1]["description"],
            "Live (Default)"
        );
        assert_eq!(form.questions[1]["options"][0]["description"], "Default");
        let yes = json!([{ "label": "Yes", "description": "Default" }, { "label": "No" }]);
        assert_eq!(form.questions[2]["options"], yes);
        assert_eq!(form.questions[3]["options"][0]["label"], "v1");
        let want = json!({ "env": "prod", "all": ["dev"], "dry": true, "tag": "v1" });
        assert_eq!(reply(&form, json!({})), want);
        let other = json!({ "env": "Dev", "all": "Prod", "dry": "No", "tag": " x " });
        let want = json!({ "env": "dev", "all": ["prod"], "dry": false, "tag": " x " });
        assert_eq!(reply(&form, other), want);
        assert_eq!(reply(&form, json!({ "dry": "Maybe" })), declined());
    }

    #[test]
    fn a_needed_choice_and_its_other_field_are_two_questions() {
        let choice = json!({ "type": "string", "enum": ["a", "b"] });
        let form = json!({ "q": choice, "q_other": { "type": "string" } });
        for required in ["q", "q_other"] {
            let form = read(form.clone(), &[required]).unwrap();
            assert_eq!(form.questions.len(), 2);
            assert_eq!(form.questions[0]["allowOther"], false);
        }
        assert_eq!(read(form, &[]).unwrap().questions.len(), 1);
    }
}
