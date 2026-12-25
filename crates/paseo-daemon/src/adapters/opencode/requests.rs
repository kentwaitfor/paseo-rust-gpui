//! What OpenCode asks the user: for permissions, and questions in forms.

use std::collections::HashSet;

use indexmap::IndexMap;
use paseo_core::agents::{Action, Answer, Request, RequestKind};
use serde_json::{Map, Value, json};

use super::ID;
use super::bridge::Tools;
use super::wire::{Form, Permission, Question};
use crate::providers::ProviderError;

const ALWAYS: &str = "always";

/// OpenCode takes a question back without a word if the tool that asked was stopped.
pub fn dropped() -> Answer {
    Answer::too_late("OpenCode no longer has this request.")
}

/// Everything that waits for an answer, in the order in which it came.
#[derive(Debug, Default)]
pub struct Requests {
    open: IndexMap<String, Open>,
    /// A list from the server can be older than the answer to one of these.
    over: HashSet<String>,
}

#[derive(Debug)]
struct Open {
    /// The conversation that asks: the agent's, or the one of a helper.
    session: String,
    request: Request,
    /// If it is a question.
    form: Option<Form>,
    /// The answer is on its way.
    answering: bool,
}

/// What an answer is for OpenCode.
#[derive(Debug, PartialEq)]
pub enum Reply {
    Permission(Value),
    Form(Value),
    /// The user does not answer the question.
    Dismiss,
}

impl Requests {
    pub fn all(&self) -> impl Iterator<Item = &Request> {
        self.open.values().map(|open| &open.request)
    }

    pub fn owner(&self, id: &str) -> Option<&str> {
        self.open.get(id).map(|open| open.session.as_str())
    }

    pub fn has_any_of(&self, session: &str) -> bool {
        self.open.values().any(|open| open.session == session)
    }

    /// Compares with what OpenCode waits for in one conversation now. Returns what is new, and the ids of those that
    /// are gone.
    pub fn compare(
        &mut self,
        session: &str,
        permissions: Vec<Permission>,
        forms: Vec<Form>,
        tools: &Tools,
    ) -> (Vec<Request>, Vec<String>) {
        let ids = permissions.iter().map(|permission| &permission.id);
        let ids = ids.chain(forms.iter().map(|form| &form.id));
        let there: HashSet<_> = ids.cloned().collect();
        let gone = self.open.iter();
        let gone = gone.filter(|(id, open)| {
            open.session == session && !open.answering && !there.contains(*id)
        });
        let gone: Vec<_> = gone.map(|(id, _)| id.clone()).collect();
        for id in &gone {
            self.settle(id);
        }
        let permissions = permissions.into_iter().map(|one| (about(one, tools), None));
        let forms = forms.into_iter().map(|form| (question(&form), Some(form)));
        let mut new = vec![];
        for (request, form) in permissions.chain(forms) {
            if self.open.contains_key(&request.id) || self.over.contains(&request.id) {
                continue;
            }
            new.push(request.clone());
            let open = Open {
                session: session.into(),
                request,
                form,
                answering: false,
            };
            self.open.insert(open.request.id.clone(), open);
        }
        (new, gone)
    }

    /// The user answers. What OpenCode says about this request doesn't count until
    /// [`Self::settle`] or [`Self::reopen`].
    pub fn answer(&mut self, id: &str, answer: &Answer) -> Result<Reply, ProviderError> {
        let open = self.open.get_mut(id);
        let open = open.ok_or_else(|| ProviderError(format!("No pending request {id}")))?;
        let reply = match (&open.form, answer) {
            (Some(_), Answer::Deny { .. }) => Reply::Dismiss,
            (Some(form), Answer::Allow { updated_input, .. }) => {
                Reply::Form(json!({ "answer": answers(form, updated_input.as_ref())? }))
            }
            (None, Answer::Deny { message, .. }) => {
                let mut body = json!({ "decision": "reject" });
                if let Some(message) = message {
                    body["message"] = message.as_str().into();
                }
                Reply::Permission(body)
            }
            (
                None,
                Answer::Allow {
                    selected_action_id, ..
                },
            ) => {
                let always = selected_action_id.as_deref() == Some(ALWAYS);
                let decision = if always { ALWAYS } else { "once" };
                Reply::Permission(json!({ "decision": decision }))
            }
        };
        open.answering = true;
        Ok(reply)
    }

    /// The answer did not arrive.
    pub fn reopen(&mut self, id: &str) {
        if let Some(open) = self.open.get_mut(id) {
            open.answering = false;
        }
    }

    /// `false` if it was over already.
    pub fn settle(&mut self, id: &str) -> bool {
        let known = self.open.shift_remove(id).is_some();
        if known {
            self.over.insert(id.into());
        }
        known
    }

    /// Somebody else answered. `false` if that is no news.
    pub fn settle_unasked(&mut self, id: &str) -> bool {
        let answering = self.open.get(id).is_some_and(|open| open.answering);
        !answering && self.settle(id)
    }
}

fn about(permission: Permission, tools: &Tools) -> Request {
    let action = |id: &str, label: &str, behavior: &str| Action {
        id: id.into(),
        label: label.into(),
        behavior: behavior.into(),
        variant: None,
        intent: None,
    };
    let message = permission.message;
    Request {
        mcp: tools.identify(&permission.action),
        name: permission.action,
        kind: RequestKind::Tool,
        description: Some(message.unwrap_or_else(|| permission.resources.join("\n"))),
        actions: Some(vec![
            action("once", "Allow once", "allow"),
            action(ALWAYS, "Always allow", "allow"),
            action("reject", "Deny", "deny"),
        ]),
        ..empty(permission.id)
    }
}

fn question(form: &Form) -> Request {
    let questions = form.fields.iter().map(|field| {
        let header = field.title.as_ref().unwrap_or(&field.key);
        let mut question = json!({
            "header": header,
            "question": field.description.as_ref().unwrap_or(header),
        });
        if let Some(options) = &field.options {
            question["options"] = json!(options);
        }
        question["multiSelect"] = (field.kind == "multiselect").into();
        question["allowOther"] = field.custom.into();
        question
    });
    let questions = Value::Array(questions.collect());
    Request {
        name: "question".into(),
        kind: RequestKind::Question,
        title: Some(form.title.clone()),
        input: Some(Map::from_iter([("questions".into(), questions)])),
        ..empty(form.id.clone())
    }
}

fn empty(id: String) -> Request {
    Request {
        id,
        provider: ID.into(),
        name: String::new(),
        mcp: None,
        kind: RequestKind::Other,
        title: None,
        description: None,
        input: None,
        detail: None,
        suggestions: None,
        actions: None,
        metadata: None,
    }
}

fn answers(form: &Form, input: Option<&Map<String, Value>>) -> Result<Value, ProviderError> {
    let given = input.and_then(|input| input.get("answers")?.as_object());
    let given =
        given.ok_or_else(|| ProviderError("OpenCode question response requires answers".into()))?;
    let mut answers = Map::new();
    for field in &form.fields {
        let by_key = given.get(&field.key).filter(|value| !value.is_null());
        let by_title = || given.get(field.title.as_ref().unwrap_or(&field.key));
        let Some(value) = by_key.or_else(by_title) else {
            continue;
        };
        if field.kind == "external" {
            continue;
        }
        let answer = one_answer(field, value);
        let answer = answer.ok_or_else(|| {
            let key = &field.key;
            ProviderError(format!("Invalid answer for OpenCode question {key}"))
        })?;
        answers.insert(field.key.clone(), answer);
    }
    Ok(answers.into())
}

/// `None` if the answer does not fit the question.
fn one_answer(field: &Question, value: &Value) -> Option<Value> {
    let options = field.options.as_deref().unwrap_or_default();
    // The app sends the label that the user saw.
    let chosen = |label: &str| {
        let by_value = options.iter().find(|option| option.value == label);
        let by_label = || options.iter().find(|option| option.label == label);
        let found = by_value.or_else(by_label);
        Value::from(found.map_or(label, |option| &option.value))
    };
    match (field.kind.as_str(), value) {
        ("string", Value::String(text)) => Some(chosen(text)),
        ("multiselect", Value::Array(all)) => {
            let all = all.iter().map(|one| one.as_str().map(chosen));
            Some(all.collect::<Option<Vec<_>>>()?.into())
        }
        ("multiselect", Value::String(text)) => {
            let labels = options.iter().map(|option| option.label.as_str());
            let (mut all, rest) = split(text, labels.collect());
            match rest {
                "" => {}
                rest if field.custom => all.push(rest),
                _ => return None,
            }
            Some(all.into_iter().map(chosen).collect::<Vec<_>>().into())
        }
        ("boolean", Value::Bool(_)) => Some(value.clone()),
        ("boolean", Value::String(text)) => text.parse::<bool>().ok().map(Value::from),
        (kind @ ("number" | "integer"), value) => number(value, kind == "integer"),
        _ => None,
    }
}

fn number(value: &Value, whole: bool) -> Option<Value> {
    let number = match value {
        Value::String(text) => text.trim().parse().ok()?,
        value => value.as_f64()?,
    };
    let is_whole = number.fract() == 0.0;
    if !number.is_finite() || (whole && !is_whole) {
        return None;
    }
    // Rounded to what fits, which only changes numbers that JavaScript can't count with either.
    let short = is_whole && number.abs() < 9e15;
    Some(if short {
        (number as i64).into()
    } else {
        number.into()
    })
}

/// Takes the labels out of an answer that names several, such as "Red, Blue, and my own words".
/// The rest is what the user wrote.
fn split<'a>(answer: &'a str, mut labels: Vec<&'a str>) -> (Vec<&'a str>, &'a str) {
    // One label can begin with another one.
    labels.sort_by_key(|label| std::cmp::Reverse(label.len()));
    let mut rest = answer;
    let mut chosen = vec![];
    while !rest.is_empty() {
        let found = labels.iter().find_map(|label| {
            let after = rest.strip_prefix(label)?;
            let after = if after.is_empty() {
                after
            } else {
                after.strip_prefix(", ")?
            };
            (!chosen.contains(label)).then_some((*label, after))
        });
        let Some((label, after)) = found else { break };
        chosen.push(label);
        rest = after;
    }
    (chosen, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow(answers: Value) -> Answer {
        Answer::Allow {
            selected_action_id: None,
            updated_input: json!({ "answers": answers }).as_object().cloned(),
            updated_permissions: None,
        }
    }

    fn permission(id: &str) -> Permission {
        let permission = json!({ "id": id, "action": "shell", "resources": ["ls", "pwd"] });
        serde_json::from_value(permission).unwrap()
    }

    fn form() -> Form {
        serde_json::from_value(json!({ "id": "f", "title": "Colors", "fields": [
            { "key": "q0", "title": "Color", "type": "string", "custom": true,
              "options": [{ "value": "r", "label": "Red" }] },
            { "key": "q1", "type": "multiselect", "description": "Which?", "options": [
                { "value": "a", "label": "One" }, { "value": "b", "label": "One, two" },
            ] },
            { "key": "q2", "type": "integer" },
            { "key": "q3", "type": "boolean" },
            { "key": "q4", "type": "external" },
        ] }))
        .unwrap()
    }

    #[test]
    fn a_permission_has_three_answers() {
        let mut requests = Requests::default();
        let (new, gone) = requests.compare("s", vec![permission("p")], vec![], &Tools::default());
        assert_eq!((new.len(), gone.len()), (1, 0));
        assert_eq!(new[0].description.as_deref(), Some("ls\npwd"));
        let yes = |action: Option<&str>| Answer::Allow {
            selected_action_id: action.map(str::to_owned),
            updated_input: None,
            updated_permissions: None,
        };
        let mut reply = |answer: Answer| requests.answer("p", &answer).unwrap();
        let body = |body: Value| Reply::Permission(body);
        assert_eq!(reply(yes(None)), body(json!({ "decision": "once" })));
        let always = body(json!({ "decision": "always" }));
        assert_eq!(reply(yes(Some("always"))), always);
        let no = body(json!({ "decision": "reject", "message": "No" }));
        assert_eq!(reply(Answer::too_late("No")), no);
        assert!(requests.answer("other", &yes(None)).is_err());
    }

    #[test]
    fn a_request_that_opencode_dropped_is_gone_unless_its_answer_is_on_its_way() {
        let mut requests = Requests::default();
        requests.compare(
            "s",
            vec![permission("a"), permission("b")],
            vec![form()],
            &Tools::default(),
        );
        requests.answer("a", &allow(json!({}))).unwrap();
        assert!(!requests.settle_unasked("a"));
        let (new, gone) = requests.compare("s", vec![], vec![form()], &Tools::default());
        assert!(new.is_empty());
        assert_eq!(gone, ["b"]);
        assert!(requests.settle("a") && !requests.settle("a"));
        // An old list still has it.
        let (new, _) =
            requests.compare("s", vec![permission("a")], vec![form()], &Tools::default());
        assert!(new.is_empty());
        assert!(requests.settle_unasked("f"));
        assert_eq!(requests.all().count(), 0);
    }

    #[test]
    fn a_question_shows_its_choices() {
        let mut requests = Requests::default();
        let (new, _) = requests.compare("s", vec![], vec![form()], &Tools::default());
        let questions = &new[0].input.as_ref().unwrap()["questions"];
        let first = json!({
            "header": "Color", "question": "Color", "multiSelect": false, "allowOther": true,
            "options": [{ "value": "r", "label": "Red" }],
        });
        assert_eq!(questions[0], first);
        assert_eq!(questions[1]["question"], "Which?");
        assert_eq!(questions[2].get("options"), None);
        let denied = requests.answer("f", &Answer::too_late("No")).unwrap();
        assert_eq!(denied, Reply::Dismiss);
    }

    #[test]
    fn answers_become_what_the_form_wants() {
        let read = |given: Value| match allow(given) {
            Answer::Allow { updated_input, .. } => answers(&form(), updated_input.as_ref()),
            Answer::Deny { .. } => unreachable!(),
        };
        let given =
            json!({ "Color": "Red", "q1": "One, two, One", "q2": " 7 ", "q3": "true", "q4": 1 });
        let want = json!({ "q0": "r", "q1": ["b", "a"], "q2": 7, "q3": true });
        assert_eq!(read(given).unwrap(), want);
        let own = json!({ "q0": "Pink", "q1": ["One", "x"], "q2": 3 });
        let want = json!({ "q0": "Pink", "q1": ["a", "x"], "q2": 3 });
        assert_eq!(read(own).unwrap(), want);
        for wrong in [
            json!({ "q1": "One, mine" }),
            json!({ "q2": 1.5 }),
            json!({ "q0": 4 }),
            json!({ "q0": null, "Color": null }),
        ] {
            let error = read(wrong).unwrap_err().to_string();
            assert!(error.starts_with("Invalid answer for OpenCode question q"));
        }
        let error = answers(&form(), None).unwrap_err().to_string();
        assert_eq!(error, "OpenCode question response requires answers");
    }
}
