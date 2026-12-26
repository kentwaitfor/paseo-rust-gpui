//! Making a workspace, perhaps with an agent in it.

use paseo_protocol::{
    AgentAttachment, AgentSnapshotPayload, CreationSnapshotPhase, CreationSnapshotWorkspace,
    CreationSubscribeRequestKind, FirstAgentContext, WorkspaceCreateRequest,
    WorkspaceCreateRequestSource as Source, WorkspaceCreateResponse, WorkspaceInitialAgent,
};

use super::{Creation, NewAgent, Progress, key};
use crate::hello::ServerInfo;
use crate::prompts::Pictures;
use crate::questions::{Ask, Failure};

/// A workspace that the user wants.
#[derive(Debug, Clone, PartialEq)]
pub struct NewWorkspace {
    /// The client's name for it. See [`NewAgent::draft`].
    pub draft: String,
    pub source: Source,
    /// Its first agent, with the folder that the workspace is made from. The daemon puts it into
    /// the new one, whatever workspace it names.
    pub agent: Option<NewAgent>,
    /// What it is for, if it has no agent. The daemon names it after this.
    pub about: String,
}

/// A workspace that is there now.
#[derive(Debug, Clone, PartialEq)]
pub struct MadeWorkspace {
    pub workspace: CreationSnapshotWorkspace,
    pub agent: Option<AgentSnapshotPayload>,
}

impl NewWorkspace {
    /// Whether the daemon goes on with both the workspace and the agent, whatever happens to the
    /// connection. Daemons before 0.8 have to be asked for one after the other, as
    /// [`Self::first_request`] and [`Self::agent_in`] do.
    pub fn is_kept(server: &ServerInfo) -> bool {
        server.can("creationLifecycle")
    }

    /// Fails if the daemon is too old for a workspace without a project.
    pub fn check(&self, server: &ServerInfo) -> Result<(), Failure> {
        let is_loose = matches!(self.source, Source::ManagedDirectory(_));
        if is_loose && !server.can("projectlessWorkspaces") {
            let error = "Update the host to start a workspace with no project.";
            return Err(Failure::NotAsked(error.into()));
        }
        Ok(())
    }

    pub fn request(&self, pictures: Pictures) -> WorkspaceCreateRequest {
        let mut request = self.bare();
        request.agent = self.agent.as_ref().map(|agent| {
            let asked = agent.asked(pictures);
            WorkspaceInitialAgent {
                config: asked.config,
                env: None,
                caller_agent_id: None,
                initial_prompt: asked.initial_prompt,
                client_message_id: asked.client_message_id,
                output_schema: None,
                images: asked.images,
                attachments: asked.attachments,
                auto_archive: None,
                internal: None,
                background: None,
                labels: None,
                metadata: None,
                agent_id: None,
            }
        });
        request.idempotency_key = Some(key(&self.draft, &request));
        request.subscribe = Some(true);
        request
    }

    /// The request for the workspace alone. It must not be sent again.
    pub fn first_request(&self, server: &ServerInfo) -> WorkspaceCreateRequest {
        let mut request = self.bare();
        let has_key = server.can("workspaceRequestReceipts");
        request.idempotency_key = has_key.then(|| key(&self.draft, &request));
        request
    }

    fn bare(&self) -> WorkspaceCreateRequest {
        WorkspaceCreateRequest {
            r#type: Default::default(),
            workspace_id: None,
            agent: None,
            subscribe: None,
            request_id: String::new(),
            idempotency_key: None,
            title: None,
            metadata: None,
            first_agent_context: self.context(),
            internal: None,
            background: None,
            caller_agent_id: None,
            source: self.source.clone(),
        }
    }

    /// What the daemon names it after.
    fn context(&self) -> Option<FirstAgentContext> {
        match &self.agent {
            Some(agent) => context(&agent.prompt.text, &agent.prompt.attachments),
            None => context(&self.about, &[]),
        }
    }

    /// The agent, for a workspace that is there now.
    pub fn agent_in(&self, workspace: &CreationSnapshotWorkspace) -> Option<NewAgent> {
        let agent = self.agent.clone()?;
        let source = match &self.source {
            Source::Directory(own) => Some(own.path.as_str()),
            Source::Worktree(own) => own.cwd.as_deref(),
            Source::ManagedDirectory(_) => None,
        };
        let below = source.and_then(|source| agent.folder.strip_prefix(source));
        let below = below.unwrap_or_default().trim_end_matches('/');
        let folder = workspace
            .workspace_directory
            .as_deref()?
            .trim_end_matches('/');
        Some(NewAgent {
            workspace: workspace.id.clone(),
            folder: format!("{folder}{below}"),
            ..agent
        })
    }
}

fn context(prompt: &str, attachments: &[AgentAttachment]) -> Option<FirstAgentContext> {
    let is_chat = |own: &&AgentAttachment| match own {
        AgentAttachment::Text(text) => text.context_kind.as_deref() == Some("chat_history"),
        _ => false,
    };
    let own = attachments.iter();
    let attachments: Vec<_> = own.filter(|own| !is_chat(own)).cloned().collect();
    let prompt = prompt.trim();
    let is_empty = prompt.is_empty() && attachments.is_empty();
    (!is_empty).then(|| FirstAgentContext {
        prompt: (!prompt.is_empty()).then(|| prompt.into()),
        attachments: Some(attachments),
    })
}

fn made(
    workspace: Option<&CreationSnapshotWorkspace>,
    agent: Option<&AgentSnapshotPayload>,
    error: Option<&str>,
    code: Option<&str>,
) -> Result<MadeWorkspace, Failure> {
    let error = error.filter(|error| !error.is_empty());
    match (workspace, error) {
        (Some(workspace), None) => Ok(MadeWorkspace {
            workspace: workspace.clone(),
            agent: agent.cloned(),
        }),
        (_, error) => Err(Failure::Refused {
            error: error.unwrap_or("Failed to create worktree").into(),
            code: code.map(Into::into),
            request: Some(WorkspaceCreateRequest::NAME.into()),
            in_answer: true,
        }),
    }
}

impl Creation for WorkspaceCreateRequest {
    type Made = MadeWorkspace;

    fn kind() -> CreationSubscribeRequestKind {
        CreationSubscribeRequestKind::Workspace
    }

    fn key(&self) -> &str {
        self.idempotency_key.as_deref().unwrap_or_default()
    }

    fn made(answer: &WorkspaceCreateResponse) -> Result<MadeWorkspace, Failure> {
        let said = &answer.payload;
        let code = said.error_code.as_deref();
        let error = said.error.as_deref();
        made(said.workspace.as_ref(), said.agent.as_ref(), error, code)
    }

    fn made_so_far(state: Progress<'_>) -> Option<Result<MadeWorkspace, Failure>> {
        use CreationSnapshotPhase::{Completed, Failed};

        matches!(state.phase, Completed | Failed)
            .then(|| made(state.workspace, state.agent, state.error, state.code))
    }
}

#[cfg(test)]
mod tests {
    use paseo_protocol::{
        WorkspaceCreateRequestSourceDirectory, WorkspaceCreateRequestSourceManagedDirectory,
    };
    use serde_json::json;

    use super::*;

    fn server(features: serde_json::Value) -> ServerInfo {
        let said = json!({ "serverId": "srv_test", "features": features });
        ServerInfo::read("server_info", said.as_object().unwrap()).unwrap()
    }

    fn new(agent: Option<NewAgent>) -> NewWorkspace {
        NewWorkspace {
            draft: "draft_1".into(),
            source: Source::Directory(Box::new(WorkspaceCreateRequestSourceDirectory {
                kind: Default::default(),
                path: "/repos/one".into(),
                project_id: Some("p".into()),
            })),
            agent,
            about: String::new(),
        }
    }

    fn agent(text: &str) -> NewAgent {
        let mut agent = NewAgent {
            draft: "draft_1".into(),
            folder: "/repos/one/below/".into(),
            provider: "echo".into(),
            ..NewAgent::default()
        };
        agent.prompt.text = text.into();
        agent
    }

    #[test]
    fn a_workspace_without_an_agent_can_be_about_something() {
        let named = |about: &str| {
            let new = NewWorkspace {
                about: about.into(),
                ..new(None)
            };
            let request = new.request(Pictures::Kept(vec![]));
            assert_eq!(request.agent, None);
            request.first_agent_context.and_then(|own| own.prompt)
        };
        assert_eq!(named(" npm run dev\n").as_deref(), Some("npm run dev"));
        assert_eq!(named("  "), None);
    }

    #[test]
    fn another_agent_is_another_workspace() {
        let request = |own: Option<NewAgent>| new(own).request(Pictures::Kept(vec![]));
        let empty = request(None);
        assert_eq!(empty.first_agent_context, None);
        let first = request(Some(agent(" One ")));
        assert_eq!(
            first.idempotency_key,
            request(Some(agent(" One "))).idempotency_key
        );
        let context = first.first_agent_context.as_ref().unwrap();
        assert_eq!(context.prompt.as_deref(), Some("One"));
        for other in [empty, request(Some(agent("Two")))] {
            assert_ne!(first.idempotency_key, other.idempotency_key);
        }
    }

    #[test]
    fn an_older_daemon_gets_the_workspace_first() {
        let new = new(Some(agent("One")));
        let request = new.first_request(&server(json!({})));
        assert_eq!((request.agent, request.idempotency_key), (None, None));
        let request = new.first_request(&server(json!({ "workspaceRequestReceipts": true })));
        assert!(request.idempotency_key.is_some());
        let made: CreationSnapshotWorkspace = serde_json::from_value(json!({
            "id": "w", "projectId": "p", "projectDisplayName": "One", "projectRootPath": "/repos/one",
            "workspaceDirectory": "/trees/two/", "projectKind": "git", "workspaceKind": "worktree",
            "name": "two", "status": "done", "activityAt": null,
        }))
        .unwrap();
        let agent = new.agent_in(&made).unwrap();
        assert_eq!(
            (&*agent.workspace, &*agent.folder),
            ("w", "/trees/two/below")
        );
    }

    #[test]
    fn only_a_new_enough_daemon_makes_one_without_a_project() {
        let managed = WorkspaceCreateRequestSourceManagedDirectory {
            kind: Default::default(),
        };
        let mut new = new(None);
        assert!(new.check(&server(json!({}))).is_ok());
        new.source = Source::ManagedDirectory(Box::new(managed));
        assert!(
            new.check(&server(json!({ "projectlessWorkspaces": true })))
                .is_ok()
        );
        let refused = new.check(&server(json!({}))).unwrap_err();
        let error = "Update the host to start a workspace with no project.";
        assert_eq!(refused.to_string(), error);
    }
}
