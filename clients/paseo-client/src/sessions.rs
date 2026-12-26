//! Sessions that somebody had with a provider outside of Paseo, and going on with one as an agent.

use paseo_protocol::{
    AgentSnapshotPayload, FetchRecentProviderSessionsRequestMessage, ImportAgentRequestMessage,
    StatusMessage,
};
use serde_json::Value;

use crate::questions::{Ask, Failure};

/// Which sessions of a provider to list, with the latest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub provider: String,
    /// Only those of this folder.
    pub folder: Option<String>,
    /// Only those with this in them, unless it is empty.
    pub text: String,
    pub limit: u32,
}

impl Wanted {
    pub fn question(&self) -> FetchRecentProviderSessionsRequestMessage {
        let text = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
        FetchRecentProviderSessionsRequestMessage {
            r#type: Default::default(),
            request_id: String::new(),
            cwd: self.folder.as_deref().and_then(text),
            providers: Some(vec![self.provider.clone()]),
            since: None,
            limit: Some(self.limit.into()),
            query: text(&self.text),
        }
    }
}

/// A session to go on with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub provider: String,
    /// The provider's name for it.
    pub handle: String,
    pub folder: String,
    /// `None` leaves it to the daemon, by the folder.
    pub workspace: Option<String>,
}

impl Import {
    pub fn question(&self) -> ImportAgentRequestMessage {
        ImportAgentRequestMessage {
            r#type: Default::default(),
            provider: None,
            provider_id: Some(self.provider.clone()),
            session_id: None,
            provider_handle_id: Some(self.handle.clone()),
            cwd: Some(self.folder.clone()),
            workspace_id: self.workspace.clone(),
            new_workspace: None,
            labels: None,
            request_id: String::new(),
        }
    }
}

/// The agent that goes on with the session.
pub fn imported(answer: &StatusMessage) -> Result<AgentSnapshotPayload, Failure> {
    type Asked = ImportAgentRequestMessage;

    let said = &answer.payload;
    let broken = || Failure::Broken(Asked::ANSWER.into());
    match &*said.status {
        "agent_resumed" => {
            let agent = said.extra.get("agent").cloned().unwrap_or_default();
            serde_json::from_value(agent).map_err(|_| broken())
        }
        "agent_create_failed" => {
            let text = |key: &str| said.extra.get(key).and_then(Value::as_str);
            Err(Failure::Refused {
                error: text("error").ok_or_else(broken)?.into(),
                code: text("errorCode").map(Into::into),
                request: Some(Asked::NAME.into()),
                in_answer: true,
            })
        }
        _ => Err(broken()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{from_value, json};

    use super::*;

    #[test]
    fn only_what_the_user_wants_is_asked_for() {
        let mut wanted = Wanted {
            provider: "echo".into(),
            folder: None,
            text: String::new(),
            limit: 15,
        };
        let asked = |wanted: &Wanted| serde_json::to_value(wanted.question()).unwrap();
        let name = "fetch_recent_provider_sessions_request";
        let short = json!({ "type": name, "requestId": "", "providers": ["echo"], "limit": 15 });
        assert_eq!(asked(&wanted), short);
        wanted.folder = Some("/src".into());
        wanted.text = "fix".into();
        let long = asked(&wanted);
        assert_eq!(
            (&long["cwd"], &long["query"]),
            (&json!("/src"), &json!("fix"))
        );
    }

    #[test]
    fn a_daemon_says_why_there_is_no_agent() {
        let answer = |payload| {
            let answer: StatusMessage =
                from_value(json!({ "type": "status", "payload": payload })).unwrap();
            imported(&answer).unwrap_err()
        };
        let refused = answer(json!({
            "status": "agent_create_failed", "requestId": "r", "error": "It is gone",
        }));
        assert_eq!(refused.to_string(), "It is gone");
        for broken in [
            json!({ "status": "agent_resumed", "requestId": "r", "agent": {} }),
            json!({ "status": "agent_create_failed", "requestId": "r" }),
            json!({ "status": "agent_created", "requestId": "r" }),
        ] {
            assert!(matches!(answer(broken), Failure::Broken(_)));
        }
    }
}
