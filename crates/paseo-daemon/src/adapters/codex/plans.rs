//! The plans that Codex makes in planning mode. Codex only writes them down, so this daemon asks the
//! user about them.

use paseo_core::agents::{Action, Answer, Request, RequestKind};
use paseo_core::timeline::{Item, ToolCall, ToolStatus};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::ID;
use crate::providers::{Event, Unanswered, What};

/// A plan that waits for the user.
pub struct Plan {
    /// The turn that made it.
    turn: String,
    request: Request,
    text: String,
}

/// Text in the form in which Paseo keeps a plan.
pub fn tidy(text: &str) -> String {
    let lines: Vec<_> = text.split('\n').map(str::trim_end).collect();
    lines.join("\n").trim().to_owned()
}

/// Older versions of Codex tell a plan in steps.
pub fn from_steps(steps: &Value) -> String {
    let steps = steps.as_array().into_iter().flatten();
    let steps = steps
        .filter_map(|step| step["step"].as_str())
        .map(str::trim);
    let lines = steps.filter(|step| !step.is_empty());
    let lines = lines.map(|step| match is_marked(step) {
        true => step.to_owned(),
        false => format!("- {step}"),
    });
    tidy(&lines.collect::<Vec<_>>().join("\n"))
}

/// Whether the line is a heading or in a list already.
fn is_marked(line: &str) -> bool {
    let Some((mark, _)) = line.split_once(char::is_whitespace) else {
        return false;
    };
    let is_heading = (1..=6).contains(&mark.len()) && mark.bytes().all(|byte| byte == b'#');
    let number = mark.strip_suffix('.');
    let is_number = number
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
    is_heading || is_number || ["-", "*", "+"].contains(&mark)
}

impl Plan {
    pub fn new(turn: &str, text: String) -> Self {
        let button = |id: &str, label: &str, behavior: &str, variant: &str| Action {
            id: id.into(),
            label: label.into(),
            behavior: behavior.into(),
            variant: Some(variant.into()),
            intent: Some(id.into()),
        };
        let shown: Value = text.as_str().into();
        let metadata = [
            ("planText".into(), shown.clone()),
            ("source".into(), "codex_plan_approval".into()),
        ];
        let request = Request {
            id: format!("permission-{}", Uuid::new_v4()),
            provider: ID.into(),
            name: "CodexPlanApproval".into(),
            mcp: None,
            kind: RequestKind::Plan,
            title: Some("Plan".into()),
            description: Some("Review the proposed plan before implementation starts.".into()),
            input: Some(Map::from_iter([("plan".into(), shown)])),
            detail: None,
            suggestions: None,
            actions: Some(vec![
                button("dismiss", "Dismiss", "deny", "danger"),
                button("implement", "Implement", "allow", "primary"),
            ]),
            metadata: Some(Map::from_iter(metadata)),
        };
        Self {
            turn: turn.into(),
            request,
            text,
        }
    }

    /// The one that this request is about, if it is about one.
    pub fn of(Unanswered { request, turn }: Unanswered) -> Option<Self> {
        let text = request.metadata.as_ref()?.get("planText")?.as_str()?.into();
        Some(Self {
            turn: turn.unwrap_or_default(),
            request,
            text,
        })
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn id(&self) -> &str {
        &self.request.id
    }

    /// Asks the user. The row comes first, so that it keeps its place before a later message.
    pub fn asked(&self) -> [What; 2] {
        let row = self.row(ToolStatus::Running, None);
        [row, What::Asked(Box::new(self.request.clone()))]
    }

    /// `turn` is the one that runs now.
    pub fn answered(self, answer: Answer, turn: &str) -> [Event; 2] {
        let approved = matches!(answer, Answer::Allow { .. });
        let metadata = Map::from_iter([("approved".into(), approved.into())]);
        self.over(ToolStatus::Completed, metadata, answer, turn)
    }

    /// Nobody can answer any more.
    pub fn given_up(self, turn: &str) -> [Event; 2] {
        let answer = Answer::too_late("Interrupted");
        self.over(ToolStatus::Canceled, Map::new(), answer, turn)
    }

    fn over(
        self,
        status: ToolStatus,
        metadata: Map<String, Value>,
        answer: Answer,
        turn: &str,
    ) -> [Event; 2] {
        let row = Event {
            what: self.row(status, Some(metadata)),
            turn: self.turn,
        };
        let request = self.request.id;
        let answered = Event {
            what: What::Answered { request, answer },
            turn: turn.into(),
        };
        [row, answered]
    }

    fn row(&self, status: ToolStatus, metadata: Option<Map<String, Value>>) -> What {
        What::Item(Item::from(ToolCall {
            call_id: self.request.id.clone(),
            agent_message: None,
            name: "plan_approval".into(),
            mcp: None,
            status,
            error: None,
            detail: json!({ "type": "plan", "text": self.text }),
            metadata,
        }))
    }

    /// What Codex is told once the user agrees.
    pub fn order(&self) -> String {
        format!(
            "The user approved the plan. Implement it now. Do not restate or revise the plan \
             unless blocked.\n\nApproved plan:\n\n{}\n\nCarry out the work, make the necessary \
             code changes, and verify the result.",
            self.text
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_become_a_list_unless_they_have_a_form_of_their_own() {
        let steps = [
            "one ", " ", "## Two", "- three", "12. four", "#five", "1.six",
        ];
        let steps: Vec<_> = steps.iter().map(|step| json!({ "step": step })).collect();
        let expected = "- one\n## Two\n- three\n12. four\n- #five\n- 1.six";
        assert_eq!(from_steps(&steps.into()), expected);
        assert_eq!(from_steps(&json!([{ "step": null }, {}])), "");
    }

    #[test]
    fn a_plan_has_no_spaces_at_the_ends_of_its_lines() {
        assert_eq!(tidy("\n # Plan  \n\n\tdo it \n"), "# Plan\n\n\tdo it");
    }
}
