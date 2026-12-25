//! What an agent asks the user before it goes on.

use paseo_client::chat::{ToolCall, ToolStatus};
use paseo_protocol::{
    AgentPermissionRequestPayload as Request, AgentPermissionRequestPayloadActionsItemBehavior,
    AgentPermissionRequestPayloadActionsItemVariant as Variant,
    AgentPermissionRequestPayloadDetail as Detail,
    AgentPermissionRequestPayloadDetailUnknown as Unknown, AgentPermissionRequestPayloadKind,
    AgentPermissionResponse, AgentPermissionResponseAllow, AgentPermissionResponseDeny,
};
use serde_json::Value;

use crate::call::{Place, Told, tell};
use crate::questions::Questions;

/// Something that waits for the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Approval {
    pub id: String,
    pub asks: Asks,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Asks {
    /// May the agent do this?
    Leave(Leave),
    Answers(Questions),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Leave {
    pub title: String,
    pub about: Option<String>,
    pub plan: Option<String>,
    /// What the tool would do. `None` if it is all about the plan.
    pub tool: Option<Told>,
    pub actions: Vec<Action>,
}

/// One of the answers to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub id: String,
    pub label: String,
    pub allows: bool,
    pub is_primary: bool,
}

impl Action {
    #[must_use]
    pub fn response(&self) -> AgentPermissionResponse {
        let id = Some(self.id.clone());
        if self.allows {
            AgentPermissionResponse::Allow(Box::new(AgentPermissionResponseAllow {
                behavior: Default::default(),
                selected_action_id: id,
                updated_input: None,
                updated_permissions: None,
            }))
        } else {
            deny(id, "Denied by user")
        }
    }
}

pub(crate) fn deny(action: Option<String>, message: &str) -> AgentPermissionResponse {
    AgentPermissionResponse::Deny(Box::new(AgentPermissionResponseDeny {
        behavior: Default::default(),
        selected_action_id: action,
        message: Some(message.into()),
        interrupt: None,
    }))
}

/// `None` if the request is a question that cannot be read. Paseo shows nothing then either.
#[must_use]
pub fn approval(request: &Request) -> Option<Approval> {
    let asks = match request.kind {
        AgentPermissionRequestPayloadKind::Question => {
            let input = request.input.clone()?.into_iter().collect();
            Asks::Answers(Questions::read(&input)?)
        }
        _ => Asks::Leave(leave(request)),
    };
    Some(Approval {
        id: request.id.clone(),
        asks,
    })
}

fn leave(request: &Request) -> Leave {
    let is_plan = request.kind == AgentPermissionRequestPayloadKind::Plan;
    let title = if is_plan {
        "Plan".into()
    } else if request.mcp.is_some() {
        tell(&call(request, ToolStatus::Running), Place::default()).label
    } else {
        request.title.as_ref().unwrap_or(&request.name).clone()
    };
    Leave {
        title,
        about: request
            .description
            .clone()
            .filter(|about| !about.is_empty()),
        plan: plan(request),
        // It did not run yet, but nothing more comes before the user agrees.
        tool: (!is_plan).then(|| tell(&call(request, ToolStatus::Completed), Place::default())),
        actions: actions(request, is_plan),
    }
}

/// The call that waits, as it would show in the chat.
fn call(request: &Request, status: ToolStatus) -> ToolCall {
    let unknown = || {
        let input = request.input.as_ref();
        let input = input.and_then(|input| serde_json::to_value(input).ok());
        let known = |value: Value| serde_json::from_value(value).expect("it can be anything");
        Detail::Unknown(Box::new(Unknown {
            r#type: Default::default(),
            input: known(input.unwrap_or_default()),
            output: known(Value::Null),
        }))
    };
    ToolCall {
        provider: request.provider.clone(),
        call_id: request.id.clone(),
        name: request.name.clone(),
        mcp: request.mcp.clone(),
        status,
        detail: request.detail.clone().unwrap_or_else(unknown),
        metadata: None,
        agent_message: None,
    }
}

fn plan(request: &Request) -> Option<String> {
    let text = |value: &Value| {
        let text = value.as_str().filter(|text| !text.is_empty());
        text.map(String::from)
    };
    let known = request.metadata.as_ref();
    let known = known.and_then(|all| all.get("planText").and_then(text));
    known.or_else(|| request.input.as_ref()?.get("plan").and_then(text))
}

fn actions(request: &Request, is_plan: bool) -> Vec<Action> {
    let own = request.actions.iter().flatten().map(|action| Action {
        id: action.id.clone(),
        label: action.label.clone(),
        allows: action.behavior == AgentPermissionRequestPayloadActionsItemBehavior::Allow,
        is_primary: action.variant == Some(Variant::Primary),
    });
    let own: Vec<_> = own.collect();
    if !own.is_empty() {
        return own;
    }
    let action = |id: &str, label: &str, allows| Action {
        id: id.into(),
        label: label.into(),
        allows,
        is_primary: allows,
    };
    let accept = if is_plan { "Implement" } else { "Accept" };
    vec![
        action("reject", "Deny", false),
        action("accept", accept, true),
    ]
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::call::Section;

    fn read(kind: &str, more: &Value) -> Leave {
        let mut request = json!({ "id": "r", "provider": "mock", "name": "Bash", "kind": kind });
        let more = more.as_object().unwrap().clone();
        request.as_object_mut().unwrap().extend(more);
        let request = serde_json::from_value(request).unwrap();
        match approval(&request).unwrap().asks {
            Asks::Leave(leave) => leave,
            Asks::Answers(_) => panic!("it is no question"),
        }
    }

    #[test]
    fn a_tool_shows_what_it_would_do() {
        let detail = json!({ "type": "shell", "command": "ls" });
        let leave = read("tool", &json!({ "title": "Run it?", "detail": detail }));
        assert_eq!(leave.title, "Run it?");
        let section = Section::Command {
            command: "ls".into(),
            output: None,
        };
        assert_eq!(leave.tool.unwrap().sections, [section]);
        let labels: Vec<_> = leave.actions.iter().map(|own| own.label.as_str()).collect();
        assert_eq!(labels, ["Deny", "Accept"]);

        let leave = read("tool", &json!({ "description": "" }));
        assert_eq!((leave.title.as_str(), leave.about), ("Bash", None));
        let tool = leave.tool.unwrap();
        assert!(tool.sections.is_empty() && !tool.is_waiting);
    }

    #[test]
    fn a_tool_of_a_server_is_called_as_in_the_chat() {
        let mcp = json!({ "server": "docs", "tool": "search" });
        let leave = read("tool", &json!({ "title": "Something else", "mcp": mcp }));
        assert_eq!(leave.title, "docs.search");
    }

    #[test]
    fn a_plan_comes_from_two_places() {
        let input = json!({ "plan": "from the input" });
        let leave = read("plan", &json!({ "input": input, "metadata": {} }));
        assert_eq!(leave.plan.as_deref(), Some("from the input"));
        assert_eq!(leave.title, "Plan");
        assert_eq!(leave.tool, None);
        assert_eq!(leave.actions[1].label, "Implement");
        let known = json!({ "planText": "the known one" });
        let leave = read("plan", &json!({ "input": input, "metadata": known }));
        assert_eq!(leave.plan.as_deref(), Some("the known one"));
    }

    #[test]
    fn an_answer_names_the_action() {
        let action = json!({ "id": "always", "label": "Always", "behavior": "allow" });
        let leave = read("tool", &json!({ "actions": [action] }));
        assert_eq!(leave.actions.len(), 1);
        let said = serde_json::to_value(leave.actions[0].response()).unwrap();
        assert_eq!(
            said,
            json!({ "behavior": "allow", "selectedActionId": "always" })
        );
        let no = read("tool", &json!({})).actions[0].response();
        assert_eq!(
            serde_json::to_value(no).unwrap(),
            json!({ "behavior": "deny", "selectedActionId": "reject", "message": "Denied by user" })
        );
    }
}
