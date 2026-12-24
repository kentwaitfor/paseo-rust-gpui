//! What an agent may use without asking a person.

use serde::{Deserialize, Serialize};

use super::{Answer, Request};

/// In the form that Paseo sends and saves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPolicy {
    pub preapproved: Vec<ToolRef>,
    /// What happens to every other request. A person decides if this is not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmatched: Option<Unmatched>,
    /// What the agent is told when a request is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deny_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ToolRef {
    /// One of a tool server.
    Mcp { server: String, tool: String },
    /// One of the provider itself.
    Tool { name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unmatched {
    Ask,
    Deny,
}

/// Never empty: some providers end the turn if a refusal says nothing.
const REFUSED: &str = "This request was refused automatically: no person is available to approve \
    tools or answer questions. Do not ask. Continue without this tool call, or do the work \
    another way that needs no approval.";

impl ToolRef {
    fn is_about(&self, request: &Request) -> bool {
        match (self, &request.mcp) {
            (Self::Mcp { server, tool }, Some(about)) => {
                *server == about.server && *tool == about.tool
            }
            // Two servers can have a tool with the same name.
            (Self::Tool { name }, None) => *name == request.name,
            _ => false,
        }
    }
}

impl ToolPolicy {
    /// The answer to a request, or `None` if a person decides.
    pub fn answer(&self, request: &Request) -> Option<Answer> {
        if self.preapproved.iter().any(|tool| tool.is_about(request)) {
            return Some(Answer::Allow {
                selected_action_id: None,
                updated_input: None,
                updated_permissions: None,
            });
        }
        if self.unmatched != Some(Unmatched::Deny) {
            return None;
        }
        let own = self.deny_message.as_deref().map(str::trim);
        let message = own.filter(|own| !own.is_empty()).unwrap_or(REFUSED);
        Some(Answer::too_late(message))
    }

    /// The policy of an agent that works for one with the policy `parent`. If nobody answers for
    /// the parent, nobody does for this one either. Approvals do not carry over.
    pub fn under(own: Option<Self>, parent: Option<&Self>) -> Option<Self> {
        let Some(parent) = parent.filter(|one| one.unmatched == Some(Unmatched::Deny)) else {
            return own;
        };
        let (preapproved, message) = match own {
            Some(own) => (own.preapproved, own.deny_message),
            None => (vec![], None),
        };
        Some(Self {
            preapproved,
            unmatched: Some(Unmatched::Deny),
            deny_message: message.or_else(|| parent.deny_message.clone()),
        })
    }

    /// The approved tools of tool servers, each as its server and its own name.
    pub fn approved_on_servers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.preapproved.iter().filter_map(|tool| match tool {
            ToolRef::Mcp { server, tool } => Some((&**server, &**tool)),
            ToolRef::Tool { .. } => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn policy(value: serde_json::Value) -> ToolPolicy {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_policy_answers_for_the_tools_that_it_names() {
        let asked = |name: &str, mcp: serde_json::Value| -> Request {
            let request = json!({
                "id": "r", "provider": "p", "name": name, "kind": "tool", "mcp": mcp,
            });
            serde_json::from_value(request).unwrap()
        };
        let read = asked("read", json!({ "server": "docs", "tool": "read" }));
        let own = asked("read", json!(null));
        let mut some = policy(json!({ "preapproved": [
            { "kind": "mcp", "server": "docs", "tool": "read" },
        ] }));
        assert!(matches!(some.answer(&read), Some(Answer::Allow { .. })));
        assert_eq!(some.answer(&own), None);
        some.unmatched = Some(Unmatched::Ask);
        assert_eq!(some.answer(&own), None);
        some.unmatched = Some(Unmatched::Deny);
        assert_eq!(some.answer(&own), Some(Answer::too_late(REFUSED)));
        some.deny_message = Some(" ".into());
        assert_eq!(some.answer(&own), Some(Answer::too_late(REFUSED)));
        some.deny_message = Some(" No. ".into());
        assert_eq!(some.answer(&own), Some(Answer::too_late("No.")));

        let named = policy(json!({ "preapproved": [{ "kind": "tool", "name": "read" }] }));
        assert!(matches!(named.answer(&own), Some(Answer::Allow { .. })));
        assert_eq!(named.answer(&read), None);
    }

    #[test]
    fn refusals_carry_over_to_agents_that_work_for_others() {
        let tool = json!([{ "kind": "tool", "name": "read" }]);
        let parent = policy(json!({
            "preapproved": tool, "unmatched": "deny", "denyMessage": "No.",
        }));
        let ask = policy(json!({ "preapproved": [], "unmatched": "ask" }));
        assert_eq!(ToolPolicy::under(None, None), None);
        assert_eq!(ToolPolicy::under(None, Some(&ask)), None);
        assert_eq!(
            ToolPolicy::under(None, Some(&parent)),
            Some(policy(
                json!({ "preapproved": [], "unmatched": "deny", "denyMessage": "No." })
            ))
        );
        let own = policy(json!({ "preapproved": tool, "denyMessage": "Later." }));
        assert_eq!(
            ToolPolicy::under(Some(own), Some(&parent)),
            Some(policy(
                json!({ "preapproved": tool, "unmatched": "deny", "denyMessage": "Later." })
            ))
        );
    }
}
