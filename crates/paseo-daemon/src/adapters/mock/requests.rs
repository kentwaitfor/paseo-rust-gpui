//! The questions that the test provider asks when a message wants them.

use paseo_core::agents::{Action, Request, RequestKind};
use serde_json::{Value, json};

use super::script::asks_for;

/// `prompt` is in the form of [`super::script::plain`].
pub fn request_for(prompt: &str, turn: &str) -> Option<Request> {
    if asks_for(prompt, "plan approval") {
        return Some(plan(turn));
    }
    if asks_for(prompt, "permission with long options") {
        return Some(long_options(turn));
    }
    asks_for(prompt, "question").then(|| Request {
        id: format!("mock-questions-{turn}"),
        name: "MockQuestions".into(),
        kind: RequestKind::Question,
        title: Some("Questions".into()),
        input: json!({ "questions": questions(prompt) })
            .as_object()
            .cloned(),
        ..empty("mock_questions")
    })
}

fn empty(source: &str) -> Request {
    Request {
        mcp: None,
        id: String::new(),
        provider: super::ID.into(),
        name: String::new(),
        kind: RequestKind::Tool,
        title: None,
        description: None,
        input: None,
        detail: None,
        suggestions: None,
        actions: None,
        metadata: json!({ "source": source }).as_object().cloned(),
    }
}

fn plan(turn: &str) -> Request {
    let action = |id: &str, label: &str, behavior: &str, variant: &str| Action {
        id: id.into(),
        label: label.into(),
        behavior: behavior.into(),
        variant: Some(variant.into()),
        intent: Some(id.into()),
    };
    let plan = "1. Add the (c) README note.\n2. Run --name=\"my repo\".\n3. Verify ---buzz in the \
                diff.";
    Request {
        id: format!("mock-plan-{turn}"),
        name: "MockPlanApproval".into(),
        kind: RequestKind::Plan,
        title: Some("Plan".into()),
        description: Some("Review the proposed plan before implementation starts.".into()),
        input: json!({ "plan": plan }).as_object().cloned(),
        actions: Some(vec![
            action("implement", "Implement", "allow", "primary"),
            action("dismiss", "Dismiss", "deny", "secondary"),
        ]),
        ..empty("mock_plan_approval")
    }
}

/// Some agents ask with a label and a long text together on each button.
fn long_options(turn: &str) -> Request {
    let action = |id: &str, label: &str, behavior: &str| Action {
        id: id.into(),
        label: label.into(),
        behavior: behavior.into(),
        variant: Some("secondary".into()),
        intent: None,
    };
    Request {
        id: format!("mock-long-options-{turn}"),
        name: "MockLongOptions".into(),
        title: Some("How should I fix the footer so the widget renders again?".into()),
        description: Some("Footer fix".into()),
        actions: Some(vec![
            action(
                "relative-date",
                "Use built-in relative date (recommended) - Delete WidgetUpdateAgeFormatStyle and \
                 its tests; the footer uses Text(date, style: .relative). Smallest change, proven \
                 to archive. Wording becomes system style, e.g. '5 min ago'; seconds are possible \
                 on macOS 14.",
                "allow",
            ),
            action(
                "exact-wording",
                "Keep exact '1min ago' wording - Use static Text strings and add one timeline \
                 entry per minute for the next 15 min. No custom type in the archive, wording \
                 preserved. About 20 min.",
                "allow",
            ),
            action(
                "no-change",
                "No code change yet - Stop at the diagnosis; leave the branch untouched.",
                "allow",
            ),
            action("cancel", "Cancel", "deny"),
        ]),
        ..empty("mock_long_options")
    }
}

fn questions(prompt: &str) -> Value {
    if prompt.contains("with long previews") {
        let option = |label: &str| {
            let lines: Vec<_> = (1..=20)
                .map(|line| format!("{label} preview line {line}"))
                .collect();
            json!({
                "label": label,
                "description": format!("{label} layout"),
                "preview": lines.join("\n"),
            })
        };
        let options = ["Tabs", "Sidebar", "Accordion", "Single page"].map(option);
        return json!([{
            "question": "Which layout should the settings page use?",
            "header": "layout",
            "options": options,
            "multiSelect": false,
        }]);
    }
    if prompt.contains("with links") {
        return json!([
            {
                "question": "Sign in at https://example.com/login, then follow \
                             [the setup guide](https://example.com/setup). Done?",
                "header": "signIn",
                "options": [
                    {
                        "label": "Done",
                        "description": "Logs are at https://example.com/logs if sign-in fails.",
                    },
                    { "label": "Not yet, see [status](https://example.com/status)" },
                ],
                "multiSelect": false,
            },
            {
                "question": "Which checks should run?",
                "header": "checks",
                "options": [
                    { "label": "Lint", "description": "Rules: https://example.com/lint" },
                    { "label": "Typecheck" },
                ],
                "multiSelect": true,
            },
        ]);
    }
    let without_options = [
        "freewrite",
        "free-write",
        "free write",
        "freeform",
        "textonly",
        "text-only",
        "text only",
    ];
    if without_options.iter().any(|words| prompt.contains(words)) {
        return json!([
            {
                "question": "What is the GitHub private repo URL to push to?",
                "header": "repoUrl",
                "options": [],
                "multiSelect": false,
                "placeholder": "git@github.com:user/repo.git",
            },
            {
                "question": "What should the first commit message be?",
                "header": "commitMessage",
                "options": [],
                "multiSelect": false,
                "placeholder": "Initial commit",
            },
        ]);
    }
    let mut preview = String::from(ROLLOUT_PREVIEW);
    for step in 1..=40 {
        preview.push_str(&format!("// rollout step {step}\n"));
    }
    preview.push_str("// LAST PREVIEW LINE");
    json!([
        {
            "question": "Which surface should this apply to?",
            "header": "surface",
            "options": [{ "label": "App" }, { "label": "Desktop" }],
            "multiSelect": false,
        },
        {
            "question": "Which rollout should we use?",
            "header": "rollout",
            "options": [
                { "label": "Immediately" },
                { "label": "Behind feature flag", "preview": preview },
            ],
            "multiSelect": false,
        },
        {
            "question": "What success criteria should we use?",
            "header": "success",
            "options": [],
            "multiSelect": false,
            "placeholder": "Describe success...",
        },
    ])
}

const ROLLOUT_PREVIEW: &str = r#"Ship it dark behind the new-surface flag, then turn it on for internal users before everyone else.

if (flags.enabled("new-surface")) {
  render(<NewSurface />);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_chooses_the_request() {
        let asked = |prompt| request_for(prompt, "t").map(|request| (request.kind, request.id));
        let id = |id: &str| format!("mock-{id}-t");
        assert_eq!(
            asked("emit synthetic plan approval"),
            Some((RequestKind::Plan, id("plan")))
        );
        assert_eq!(
            asked("emit a synthetic permission with long options."),
            Some((RequestKind::Tool, id("long-options")))
        );
        assert_eq!(
            asked("emit synthetic questions"),
            Some((RequestKind::Question, id("questions")))
        );
        assert_eq!(asked("say hello"), None);
        let count = |prompt| questions(prompt).as_array().map(Vec::len);
        assert_eq!(count("emit synthetic question with long previews"), Some(1));
        assert_eq!(count("emit synthetic questions with links"), Some(2));
        assert_eq!(count("emit synthetic free-write questions"), Some(2));
        assert_eq!(count("emit synthetic questions"), Some(3));
    }
}
