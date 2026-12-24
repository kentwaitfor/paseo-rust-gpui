//! What an agent asks the user before it uses a tool.

use std::collections::HashMap;

use paseo_core::agents::{Action, Answer, Request, RequestKind};
use serde_json::{Map, Value, json};

use super::tools::{Tool, written};

/// The request in the form that clients get. `id` is the daemon's name for it.
pub fn request(id: &str, params: &Value, tool: &Tool) -> Request {
    let asked = &params["toolCall"];
    let title = asked["title"].as_str().unwrap_or(&tool.title).to_owned();
    let options = &params["options"];
    let text = is_choice(options).then(|| written(&asked["content"]));
    let detail = match text.flatten() {
        Some(text) => {
            json!({ "type": "plain_text", "label": title, "text": text, "icon": "wrench" })
        }
        None => tool.detail(&HashMap::new()),
    };
    let action = |option: &Value| Action {
        id: text_of(&option["optionId"]),
        label: text_of(&option["name"]),
        behavior: if allows(option) { "allow" } else { "deny" }.into(),
        variant: None,
        intent: None,
    };
    let mut metadata = Map::new();
    metadata.insert("toolCallId".into(), asked["toolCallId"].clone());
    metadata.insert("rawRequest".into(), params.clone());
    metadata.insert("options".into(), options.clone());
    Request {
        id: id.into(),
        provider: super::ID.into(),
        name: tool.name().into(),
        mcp: tool.mcp.clone(),
        kind: match tool.kind.as_deref() {
            Some("switch_mode") => RequestKind::Mode,
            _ => RequestKind::Tool,
        },
        title: Some(title),
        description: None,
        input: None,
        detail: Some(detail),
        suggestions: None,
        actions: Some(all(options).map(action).collect()),
        metadata: Some(metadata),
    }
}

/// The option for an answer. `None` if there is none like it.
pub fn chosen(options: &Value, answer: &Answer) -> Option<String> {
    let (selected, yes) = match answer {
        Answer::Allow {
            selected_action_id, ..
        } => (selected_action_id, true),
        Answer::Deny {
            selected_action_id, ..
        } => (selected_action_id, false),
    };
    let option = match selected {
        Some(selected) => {
            let option = all(options).find(|option| option["optionId"] == **selected);
            option.filter(|option| allows(option) == yes)
        }
        None => {
            let kinds = match yes {
                true => ["allow_once", "allow_always"],
                false => ["reject_once", "reject_always"],
            };
            let mut found = kinds
                .iter()
                .filter_map(|kind| all(options).find(|option| option["kind"] == *kind));
            found.next()
        }
    };
    option.map(|option| text_of(&option["optionId"]))
}

/// Whether the user has to pick one of several ways to go on, so that nobody else can say yes.
pub fn is_choice(options: &Value) -> bool {
    let mut kinds: Vec<_> = all(options).filter(|option| allows(option)).collect();
    let count = kinds.len();
    kinds.sort_by_key(|option| option["kind"].as_str());
    kinds.dedup_by_key(|option| option["kind"].as_str());
    kinds.len() < count
}

fn allows(option: &Value) -> bool {
    let kind = option["kind"].as_str().unwrap_or_default();
    kind.starts_with("allow")
}

fn all(options: &Value) -> impl Iterator<Item = &Value> {
    options.as_array().into_iter().flatten()
}

fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or_default().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow(action: Option<&str>) -> Answer {
        Answer::Allow {
            selected_action_id: action.map(Into::into),
            updated_input: None,
            updated_permissions: None,
        }
    }

    #[test]
    fn an_answer_finds_its_option() {
        let options = json!([
            { "optionId": "always", "name": "A", "kind": "allow_always" },
            { "optionId": "once", "name": "O", "kind": "allow_once" },
            { "optionId": "never", "name": "N", "kind": "reject_always" },
        ]);
        let chosen = |answer: &Answer| chosen(&options, answer);
        assert_eq!(chosen(&allow(None)).as_deref(), Some("once"));
        assert_eq!(chosen(&allow(Some("always"))).as_deref(), Some("always"));
        // This one says no.
        assert_eq!(chosen(&allow(Some("never"))), None);
        assert_eq!(chosen(&allow(Some("other"))), None);
        assert_eq!(chosen(&Answer::too_late("x")).as_deref(), Some("never"));
        assert!(!is_choice(&options));
    }

    #[test]
    fn a_choice_shows_the_question_in_it() {
        let params = json!({
            "sessionId": "s",
            "toolCall": { "toolCallId": "t", "title": "Which?", "kind": "switch_mode", "content":
                [{ "type": "content", "content": { "type": "text", "text": "Red or blue?" } }] },
            "options": [
                { "optionId": "r", "name": "Red", "kind": "allow_once" },
                { "optionId": "b", "name": "Blue", "kind": "allow_once" },
                { "optionId": "x", "name": "Stop", "kind": "reject_once" },
            ],
        });
        let tool = Tool::new("t", &params["toolCall"], None, &[]);
        let request = request("id", &params, &tool);
        assert_eq!(request.kind, RequestKind::Mode);
        let want = json!({
            "type": "plain_text", "label": "Which?", "text": "Red or blue?", "icon": "wrench",
        });
        assert_eq!(request.detail, Some(want));
        let actions = request.actions.unwrap();
        let actions: Vec<_> = actions.iter().map(|a| (&*a.id, &*a.behavior)).collect();
        assert_eq!(actions, [("r", "allow"), ("b", "allow"), ("x", "deny")]);
    }
}
