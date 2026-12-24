//! What Claude asks the user, and what it hears back.

use paseo_core::agents::{Action, Answer, Request, RequestKind};
use serde_json::{Map, Value, json};

use super::details::{Call, Progress, mcp_tool};
use super::setup;

const QUESTION: &str = "AskUserQuestion";
pub const PLAN: &str = "ExitPlanMode";

/// A request for permission as Claude Code makes it.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    pub id: &'a str,
    pub tool: &'a str,
    pub input: &'a Value,
    /// Why Claude Code asks, and what it suggests.
    pub options: &'a Value,
}

impl Ask<'_> {
    /// Whether the mode without questions covers it. What the user or their company set up, and
    /// questions that only a person can answer, still go to the user.
    pub fn is_covered_by_bypass(self) -> bool {
        let options = self.options;
        let asks_by_rule = !matches!(&options["matchedAskRule"], Value::Null | Value::Bool(false));
        let configured = ["outside_reads_blocked", "org_ask_ceiling"];
        let own = [
            "safetyCheck",
            "workingDir",
            "mode",
            "classifier",
            "asyncAgent",
        ];
        let one_of = |name: &str, list: &[&str]| {
            options[name]
                .as_str()
                .is_some_and(|value| list.contains(&value))
        };
        ![QUESTION, PLAN].contains(&self.tool)
            && !asks_by_rule
            && options["requiresUserInteraction"] != true
            && !one_of("decisionReasonCode", &configured)
            && one_of("decisionReasonType", &own)
    }

    fn kind(self) -> RequestKind {
        match self.tool {
            PLAN => RequestKind::Plan,
            QUESTION if self.input["questions"].is_array() => RequestKind::Question,
            _ => RequestKind::Tool,
        }
    }

    /// `before_plan` is the mode that a finished plan can go back to.
    pub fn request(self, before_plan: Option<&str>) -> Request {
        let kind = self.kind();
        let call = self.options["toolUseID"].as_str();
        let mut input = self.input.as_object().cloned().unwrap_or_default();
        let reason = without_colors(self.options["decisionReason"].as_str().unwrap_or_default());
        let reason = Some(reason.trim()).filter(|reason| !reason.is_empty());
        let mut description = reason.map(str::to_owned);
        let mut title = None;
        if kind == RequestKind::Question {
            let (question, choices) = summary(self.input);
            description = choices.or(description);
            title = question;
            // Paseo's own field: the user can always write another answer.
            each_question(&mut input, |question| {
                question.insert("allowOther".into(), true.into());
            });
        }
        let detail = (kind == RequestKind::Tool).then(|| {
            let (id, tool, input) = (call.unwrap_or(self.id), self.tool, self.input);
            Call { id, tool, input }.shown(Progress::Running).detail
        });
        let suggestions = self.options["suggestions"].as_array().map(|suggestions| {
            let suggestions = suggestions.iter().filter_map(Value::as_object);
            suggestions.cloned().collect()
        });
        let mut metadata = Map::new();
        if let Some(call) = call {
            metadata.insert("toolUseId".into(), call.into());
        }
        if kind == RequestKind::Plan && self.input["plan"].is_string() {
            metadata.insert("planText".into(), self.input["plan"].clone());
        }
        Request {
            id: self.id.into(),
            provider: super::ID.into(),
            name: self.tool.into(),
            mcp: mcp_tool(self.tool),
            kind,
            title,
            description,
            input: Some(input),
            detail,
            suggestions,
            actions: (kind == RequestKind::Plan).then(|| plan_actions(before_plan)),
            metadata: Some(metadata).filter(|metadata| !metadata.is_empty()),
        }
    }
}

/// The first question, and its choices in one line.
fn summary(input: &Value) -> (Option<String>, Option<String>) {
    let mut questions = input["questions"].as_array().into_iter().flatten();
    let Some(question) = questions.find(|question| question.is_object()) else {
        return (None, None);
    };
    let title = question["question"].as_str().unwrap_or_default().trim();
    if title.is_empty() {
        return (None, None);
    }
    let choices = question["options"].as_array().into_iter().flatten();
    let label = |choice: &Value| {
        let label = choice.as_str().or_else(|| choice["label"].as_str());
        label.map(|label| label.trim().to_owned())
    };
    let labels: Vec<_> = choices
        .filter_map(label)
        .filter(|label| !label.is_empty())
        .collect();
    let choices = (!labels.is_empty()).then(|| labels.join(" / "));
    (Some(title.into()), choices)
}

fn each_question(input: &mut Map<String, Value>, change: impl Fn(&mut Map<String, Value>)) {
    let questions = input.get_mut("questions").and_then(Value::as_array_mut);
    for question in questions.into_iter().flatten() {
        question.as_object_mut().into_iter().for_each(&change);
    }
}

fn plan_actions(before_plan: Option<&str>) -> Vec<Action> {
    let action = |id: &str, label: &str, behavior: &str, variant: &str, intent: &str| Action {
        id: id.into(),
        label: label.into(),
        behavior: behavior.into(),
        variant: Some(variant.into()),
        intent: Some(intent.into()),
    };
    let mut actions = vec![
        action("reject", "Reject", "deny", "danger", "dismiss"),
        action("implement", "Implement", "allow", "primary", "implement"),
    ];
    if let Some(mode) = before_plan.filter(|mode| works_alone(mode)) {
        let label = format!("Implement with {}", setup::mode_label(mode));
        let id = "implement_resume";
        actions.push(action(id, &label, "allow", "secondary", id));
    }
    actions
}

/// Whether Claude can work in this mode without asking.
fn works_alone(mode: &str) -> bool {
    ["bypassPermissions", "auto"].contains(&mode)
}

/// The mode for carrying out an approved plan.
pub fn mode_after_plan(action: Option<&str>, before_plan: Option<&str>) -> String {
    let before = before_plan.filter(|mode| action == Some("implement_resume") && works_alone(mode));
    before.unwrap_or("acceptEdits").into()
}

/// The answer in Claude's form. An error means that the request still waits.
pub fn reply(request: &Request, answer: &Answer) -> Result<Value, String> {
    let (input, permissions) = match answer {
        Answer::Allow {
            updated_input,
            updated_permissions,
            ..
        } => (updated_input.as_ref(), updated_permissions.as_deref()),
        Answer::Deny {
            message, interrupt, ..
        } => {
            let message = message.as_deref().unwrap_or("Permission request denied");
            let mut reply = json!({ "behavior": "deny", "message": message });
            if let Some(interrupt) = interrupt {
                reply["interrupt"] = (*interrupt).into();
            }
            return Ok(reply);
        }
    };
    let asked = request.input.clone().unwrap_or_default();
    let input = match request.kind {
        RequestKind::Question => answered(request, asked, input)?,
        _ => input.cloned().unwrap_or(asked),
    };
    let mut reply = json!({ "behavior": "allow", "updatedInput": input });
    let permissions = permissions.into_iter().flatten();
    let permissions: Vec<_> = permissions
        .filter(|change| is_rule_change(change))
        .collect();
    if !permissions.is_empty() {
        reply["updatedPermissions"] = json!(permissions);
    }
    Ok(reply)
}

/// The questions with the user's answers. Apps can name a question by its header, but Claude wants
/// its full text.
fn answered(
    request: &Request,
    mut input: Map<String, Value>,
    changed: Option<&Map<String, Value>>,
) -> Result<Map<String, Value>, String> {
    input.extend(changed.cloned().unwrap_or_default());
    each_question(&mut input, |question| {
        question.remove("allowOther");
    });
    let given = changed.and_then(|changed| changed.get("answers"));
    let filled = |name: &Value| {
        let name = name.as_str().filter(|name| !name.trim().is_empty())?;
        let answer = given?.get(name)?.as_str()?;
        (!answer.trim().is_empty()).then(|| Value::from(answer))
    };
    let questions = input.get("questions").and_then(Value::as_array);
    let mut answers = Map::new();
    for question in questions.into_iter().flatten() {
        let text = question["question"]
            .as_str()
            .filter(|text| !text.trim().is_empty());
        let answer = filled(&question["question"]).or_else(|| filled(&question["header"]));
        if let (Some(text), Some(answer)) = (text, answer) {
            answers.insert(text.into(), answer);
        }
    }
    if answers.is_empty() {
        return Err(format!(
            "Permission request '{}' requires updatedInput.answers keyed by a question's full text \
             or header, with a non-empty string value. The request is still pending; retry with \
             that shape.",
            request.id
        ));
    }
    input.insert("answers".into(), answers.into());
    Ok(input)
}

fn is_rule_change(change: &Map<String, Value>) -> bool {
    let text = |name: &str| change.get(name).and_then(Value::as_str);
    matches!(
        text("type"),
        Some("addRules" | "replaceRules" | "removeRules")
    ) && change.get("rules").is_some_and(Value::is_array)
        && text("behavior").is_some()
        && text("destination").is_some()
}

/// Removes the codes that color text in a terminal.
fn without_colors(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text;
    while let Some((before, code)) = rest.split_once("\u{1b}[") {
        plain.push_str(before);
        let end = code.find(|c: char| ('@'..='~').contains(&c));
        rest = end.map_or("", |end| &code[end + 1..]);
    }
    plain + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask<'a>(tool: &'a str, input: &'a Value, options: &'a Value) -> Ask<'a> {
        Ask {
            id: "p1",
            tool,
            input,
            options,
        }
    }

    fn allow(input: Value) -> Answer {
        Answer::Allow {
            selected_action_id: None,
            updated_input: input.as_object().cloned(),
            updated_permissions: None,
        }
    }

    #[test]
    fn bypass_covers_only_claudes_own_checks() {
        let input = json!({});
        let own = json!({ "decisionReasonType": "safetyCheck" });
        assert!(ask("Bash", &input, &own).is_covered_by_bypass());
        assert!(!ask(QUESTION, &input, &own).is_covered_by_bypass());
        for options in [
            json!({}),
            json!({ "decisionReasonType": "rule" }),
            json!({ "decisionReasonType": "mode", "matchedAskRule": { "rule": "x" } }),
            json!({ "decisionReasonType": "mode", "requiresUserInteraction": true }),
            json!({ "decisionReasonType": "mode", "decisionReasonCode": "org_ask_ceiling" }),
        ] {
            assert!(
                !ask("Bash", &input, &options).is_covered_by_bypass(),
                "{options}"
            );
        }
    }

    #[test]
    fn a_question_goes_out_with_a_summary_and_comes_back_by_its_text() {
        let input = json!({ "questions": [
            { "question": "Which colour?", "header": "Colour",
              "options": [{ "label": "Red" }, { "label": "Blue" }] },
        ] });
        let request = ask(QUESTION, &input, &json!({})).request(None);
        assert_eq!(request.title.as_deref(), Some("Which colour?"));
        assert_eq!(request.description.as_deref(), Some("Red / Blue"));
        assert_eq!(
            request.input.as_ref().unwrap()["questions"][0]["allowOther"],
            true
        );
        let answer = allow(json!({ "answers": { "Colour": "Blue" } }));
        let reply = super::reply(&request, &answer).unwrap();
        let input = &reply["updatedInput"];
        assert_eq!(input["answers"], json!({ "Which colour?": "Blue" }));
        assert_eq!(input["questions"][0].get("allowOther"), None);
        let empty = allow(json!({ "answers": { "Colour": " " } }));
        assert!(
            super::reply(&request, &empty)
                .unwrap_err()
                .contains("still pending")
        );
    }

    #[test]
    fn a_plan_can_go_back_to_a_mode_that_does_not_ask() {
        let input = json!({ "plan": "Do it" });
        let options = json!({ "toolUseID": "t1" });
        let request = ask(PLAN, &input, &options).request(Some("auto"));
        let actions = request.actions.unwrap();
        assert_eq!(actions[2].label, "Implement with Auto mode");
        assert_eq!(request.metadata.unwrap()["planText"], "Do it");
        assert_eq!(
            ask(PLAN, &input, &options)
                .request(Some("default"))
                .actions
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            mode_after_plan(Some("implement_resume"), Some("auto")),
            "auto"
        );
        assert_eq!(
            mode_after_plan(Some("implement"), Some("auto")),
            "acceptEdits"
        );
        assert_eq!(
            mode_after_plan(Some("implement_resume"), None),
            "acceptEdits"
        );
    }

    #[test]
    fn only_changes_to_rules_are_passed_on() {
        let input = json!({ "command": "ls" });
        let reason = json!({ "decisionReason": "\u{1b}[1mNot\u{1b}[0m allowed yet " });
        let request = ask("Bash", &input, &reason).request(None);
        assert_eq!(request.description.as_deref(), Some("Not allowed yet"));
        let rule = json!({ "type": "addRules", "rules": [], "behavior": "allow",
                           "destination": "session" });
        let mode = json!({ "type": "setMode", "mode": "auto", "destination": "session" });
        let changes = [&rule, &mode].map(|change| change.as_object().unwrap().clone());
        let answer = Answer::Allow {
            selected_action_id: None,
            updated_input: None,
            updated_permissions: Some(changes.to_vec()),
        };
        let reply = super::reply(&request, &answer).unwrap();
        assert_eq!(reply["updatedPermissions"], json!([rule]));
        assert_eq!(reply["updatedInput"], input);
    }
}
