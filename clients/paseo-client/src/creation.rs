//! Starting an agent or making a workspace, and what a chat is forked with.
//!
//! The daemon keeps one creation for each key, also over a lost connection. So a request can go to it
//! again under the same key, and there is still only one agent.

mod workspaces;

use std::collections::BTreeMap;

use paseo_protocol::{
    AgentAttachmentText, AgentCreateRequest, AgentCreateResponse, AgentForkContextRequestMessage,
    AgentSnapshotPayload, AgentTimelineCursor, CreateAgentRequestMessage,
    CreateAgentRequestMessageConfig, CreationSnapshot, CreationSnapshotPhase,
    CreationSnapshotWorkspace, CreationSubscribeRequest, CreationSubscribeRequestKind,
    SessionOutboundMessage, StatusMessage, WorkspaceCreationUpdatePayload,
};
use serde::Serialize;
use serde_json::Value;

use crate::chat::Position;
use crate::hello::ServerInfo;
use crate::prompts::{Draft, Pictures};
use crate::questions::{Ask, Failure};

pub use workspaces::{MadeWorkspace, NewWorkspace};

/// An agent that the user wants, with the first prompt for it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewAgent {
    /// The client's name for what the user writes. Together with what is in it, it tells whether two
    /// attempts are for the same agent.
    pub draft: String,
    pub workspace: String,
    pub folder: String,
    pub provider: String,
    /// `None` leaves this and the next two to the provider.
    pub model: Option<String>,
    pub mode: Option<String>,
    pub thinking: Option<String>,
    pub options: BTreeMap<String, Value>,
    pub system_prompt: Option<String>,
    pub prompt: Draft,
}

/// The request for a new agent.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// The daemon goes on with it whatever happens to the connection.
    Kept(Box<AgentCreateRequest>),
    /// Daemons before 0.8 can't take the same one twice, so it must not be sent again.
    Once(Box<CreateAgentRequestMessage>),
}

impl NewAgent {
    /// The client's name for the first prompt, by which the daemon tells of it later.
    pub fn message_id(&self) -> String {
        format!("{}:initial-message", self.draft)
    }

    /// The request without a key.
    fn asked(&self, pictures: Pictures) -> AgentCreateRequest {
        let mut attachments = self.prompt.attachments.clone();
        let images = pictures.join(&mut attachments);
        let prompt = self.prompt.text.trim();
        let text = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        let config = CreateAgentRequestMessageConfig {
            provider: self.provider.clone(),
            cwd: self.folder.clone(),
            mode_id: text(&self.mode),
            model: text(&self.model),
            thinking_option_id: text(&self.thinking),
            feature_values: None,
            title: None,
            provider_options: (!self.options.is_empty())
                .then(|| self.options.clone().into_iter().collect()),
            tool_policy: None,
            system_prompt: text(&self.system_prompt),
            mcp_servers: None,
        };
        AgentCreateRequest {
            r#type: Default::default(),
            idempotency_key: None,
            config,
            env: None,
            workspace_id: Some(self.workspace.clone()),
            caller_agent_id: None,
            worktree_name: None,
            initial_prompt: Some(prompt.to_owned()).filter(|text| !text.is_empty()),
            client_message_id: Some(self.message_id()),
            output_schema: None,
            images,
            attachments: Some(attachments).filter(|all| !all.is_empty()),
            git: None,
            worktree: None,
            auto_archive: None,
            internal: None,
            background: None,
            labels: None,
            metadata: None,
            request_id: String::new(),
            agent_id: None,
            subscribe: None,
        }
    }

    pub fn request(&self, pictures: Pictures, server: &ServerInfo) -> Request {
        let mut request = self.asked(pictures);
        let key = key(&self.draft, &request);
        if server.can("creationLifecycle") {
            request.idempotency_key = Some(key);
            request.subscribe = Some(true);
            return Request::Kept(Box::new(request));
        }
        // They refuse a key together with a prompt.
        let has_key = self.prompt.is_empty() && server.can("agentRequestReceipts");
        Request::Once(Box::new(CreateAgentRequestMessage {
            r#type: Default::default(),
            idempotency_key: has_key.then_some(key),
            config: request.config,
            env: None,
            workspace_id: request.workspace_id,
            caller_agent_id: None,
            worktree_name: None,
            initial_prompt: request.initial_prompt,
            client_message_id: request.client_message_id,
            output_schema: None,
            images: request.images,
            attachments: request.attachments,
            git: None,
            worktree: None,
            auto_archive: None,
            internal: None,
            background: None,
            labels: None,
            metadata: None,
            request_id: String::new(),
        }))
    }
}

fn key(draft: &str, request: &impl Serialize) -> String {
    let written = serde_json::to_vec(request).expect("a message can be written");
    format!("{draft}:{:016x}", hash(&written))
}

/// Tells requests of one draft apart (FNV-1a). It is the same in every version of the app.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Something that the daemon goes on to create without the client.
pub trait Creation: Ask + Clone {
    type Made;

    fn kind() -> CreationSubscribeRequestKind;
    /// Never empty, because the daemon knows it by this.
    fn key(&self) -> &str;
    fn made(answer: &Self::Answer) -> Result<Self::Made, Failure>;
    /// `None` as long as it is not done.
    fn made_so_far(state: Progress<'_>) -> Option<Result<Self::Made, Failure>>;
}

/// How far a creation is.
#[derive(Debug, Clone, Copy)]
pub struct Progress<'a> {
    /// Of the creation that this is about.
    pub key: &'a str,
    pub phase: CreationSnapshotPhase,
    /// It can be there long before its agent is.
    pub workspace: Option<&'a CreationSnapshotWorkspace>,
    pub agent: Option<&'a AgentSnapshotPayload>,
    pub error: Option<&'a str>,
    pub code: Option<&'a str>,
}

impl<'a> From<&'a CreationSnapshot> for Progress<'a> {
    fn from(told: &'a CreationSnapshot) -> Self {
        Self {
            key: &told.idempotency_key,
            phase: told.phase,
            workspace: told.workspace.as_ref(),
            agent: told.agent.as_ref(),
            error: told.error.as_deref(),
            code: told.error_code.as_deref(),
        }
    }
}

impl<'a> From<&'a WorkspaceCreationUpdatePayload> for Progress<'a> {
    fn from(told: &'a WorkspaceCreationUpdatePayload) -> Self {
        Self {
            key: &told.idempotency_key,
            phase: told.phase,
            workspace: told.workspace.as_ref(),
            agent: told.agent.as_ref(),
            error: told.error.as_deref(),
            code: told.error_code.as_deref(),
        }
    }
}

impl<'a> Progress<'a> {
    /// `None` if the message is about something else.
    pub fn of(message: &'a SessionOutboundMessage) -> Option<Self> {
        match message {
            SessionOutboundMessage::AgentCreateUpdate(update) => Some((&update.payload).into()),
            SessionOutboundMessage::WorkspaceCreateUpdate(update) => Some((&update.payload).into()),
            _ => None,
        }
    }
}

/// Asks how far a creation is, and to be told when it goes on.
pub fn follow<C: Creation>(creation: &C) -> CreationSubscribeRequest {
    CreationSubscribeRequest {
        r#type: Default::default(),
        request_id: String::new(),
        kind: C::kind(),
        idempotency_key: creation.key().into(),
        subscribe: None,
    }
}

fn made(
    agent: Option<&AgentSnapshotPayload>,
    error: Option<&str>,
    code: Option<&str>,
    request: &str,
) -> Result<AgentSnapshotPayload, Failure> {
    let error = error.filter(|error| !error.is_empty());
    match (agent, error) {
        (Some(agent), None) => Ok(agent.clone()),
        (_, error) => Err(Failure::Refused {
            error: error.unwrap_or("Agent creation failed").into(),
            code: code.map(Into::into),
            request: Some(request.into()),
            in_answer: true,
        }),
    }
}

impl Creation for AgentCreateRequest {
    type Made = AgentSnapshotPayload;

    fn kind() -> CreationSubscribeRequestKind {
        CreationSubscribeRequestKind::Agent
    }

    fn key(&self) -> &str {
        self.idempotency_key.as_deref().unwrap_or_default()
    }

    fn made(answer: &AgentCreateResponse) -> Result<AgentSnapshotPayload, Failure> {
        let said = &answer.payload;
        let creation = said.creation.as_ref();
        let code = creation.and_then(|creation| creation.error_code.as_deref());
        made(said.agent.as_ref(), said.error.as_deref(), code, Self::NAME)
    }

    fn made_so_far(state: Progress<'_>) -> Option<Result<AgentSnapshotPayload, Failure>> {
        use CreationSnapshotPhase::{Completed, Failed};

        matches!(state.phase, Completed | Failed)
            .then(|| made(state.agent, state.error, state.code, Self::NAME))
    }
}

/// What a daemon before 0.8 says of the agent.
pub fn made_at_once(answer: &StatusMessage) -> Result<AgentSnapshotPayload, Failure> {
    const NAME: &str = CreateAgentRequestMessage::NAME;

    let said = &answer.payload;
    let text = |key: &str| said.extra.get(key).and_then(Value::as_str);
    if said.status != "agent_created" {
        return made(None, text("error"), text("errorCode"), NAME);
    }
    let agent = said.extra.get("agent").cloned().unwrap_or_default();
    serde_json::from_value(agent)
        .map_err(|_| Failure::Broken(CreateAgentRequestMessage::ANSWER.into()))
}

/// Up to where a fork knows the chat.
#[derive(Debug, Clone, PartialEq)]
pub enum Boundary {
    /// Also what the agent is writing right now.
    Now,
    Row(Position),
    Message(String),
}

/// What a new agent gets to know of a chat.
#[derive(Debug, Clone, PartialEq)]
pub struct Fork {
    pub attachment: AgentAttachmentText,
    /// How many entries of the chat are in it.
    pub count: i64,
}

/// Fails if the daemon is too old.
pub fn ask_for_fork(
    agent: &str,
    boundary: Boundary,
    server: Option<&ServerInfo>,
) -> Result<AgentForkContextRequestMessage, Failure> {
    if !server.is_some_and(|server| server.can("agentForkContext")) {
        return Err(Failure::NotAsked("Update the host to use this.".into()));
    }
    let (cursor, message) = match boundary {
        Boundary::Now => (None, None),
        Boundary::Row(at) => (Some(at), None),
        Boundary::Message(id) => (None, Some(id)),
    };
    Ok(AgentForkContextRequestMessage {
        r#type: Default::default(),
        agent_id: agent.into(),
        boundary_cursor: cursor.map(|at| AgentTimelineCursor {
            epoch: at.epoch.to_string(),
            seq: at.seq,
        }),
        boundary_message_id: message,
        request_id: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn server(features: &[&str]) -> ServerInfo {
        let features: serde_json::Map<_, _> = (features.iter())
            .map(|name| ((*name).to_owned(), json!(true)))
            .collect();
        let said = json!({ "serverId": "srv_test", "features": features });
        ServerInfo::read("server_info", said.as_object().unwrap()).unwrap()
    }

    fn key(new: &NewAgent) -> String {
        match new.request(Pictures::Kept(vec![]), &server(&["creationLifecycle"])) {
            Request::Kept(request) => request.key().to_owned(),
            Request::Once(_) => panic!("a daemon that keeps creations"),
        }
    }

    #[test]
    fn only_the_same_draft_has_the_same_key() {
        let new = NewAgent {
            draft: "draft_1".into(),
            options: [("a", 1), ("b", 2)]
                .map(|(name, value)| (name.to_owned(), json!(value)))
                .into(),
            ..NewAgent::default()
        };
        assert_eq!(key(&new), key(&new.clone()));
        assert!(key(&new).starts_with("draft_1:"));
        let mut others = [new.clone(), new.clone(), new.clone()];
        others[0].prompt.text = "Hello".into();
        others[1].model = Some("large".into());
        others[2].draft = "draft_2".into();
        for other in others {
            assert_ne!(key(&new), key(&other), "{other:?}");
        }
    }

    #[test]
    fn older_daemons_get_a_key_only_without_a_prompt() {
        let mut new = NewAgent::default();
        let has_key = |new: &NewAgent, features: &[&str]| match new
            .request(Pictures::Kept(vec![]), &server(features))
        {
            Request::Once(request) => request.idempotency_key.is_some(),
            Request::Kept(_) => panic!("a daemon that keeps no creations"),
        };
        assert!(has_key(&new, &["agentRequestReceipts"]));
        assert!(!has_key(&new, &[]));
        new.prompt.text = "Hello".into();
        assert!(!has_key(&new, &["agentRequestReceipts"]));
    }

    #[test]
    fn a_fork_needs_a_new_enough_daemon() {
        let refused = ask_for_fork("a", Boundary::Now, Some(&server(&[]))).unwrap_err();
        assert_eq!(refused.to_string(), "Update the host to use this.");
        let server = server(&["agentForkContext"]);
        let asked = ask_for_fork("a", Boundary::Message("m".into()), Some(&server)).unwrap();
        assert_eq!(asked.boundary_message_id.as_deref(), Some("m"));
        assert_eq!(asked.boundary_cursor, None);
    }
}
