//! Answers to requests about conversations that a provider has from before.

use paseo_core::agents::{Agent, Config, Earlier, Plan, Session};
use paseo_core::workspaces::Wishes;
use paseo_protocol::{
    DaemonFrame, FetchRecentProviderSessionsRequestMessage,
    FetchRecentProviderSessionsResponseMessage, FetchRecentProviderSessionsResponseMessagePayload,
    FetchRecentProviderSessionsResponseMessagePayloadProviderErrorsItem, ImportAgentRequestMessage,
    RecentProviderSessionDescriptorPayload, ResumeAgentRequestMessage, SessionOutboundMessage,
};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::agent_requests::{options, tool_policy, tool_servers};
use super::outbox::Outbox;
use super::server_info::status;
use super::{Daemon, describe_agent, recoveries};
use crate::adapters::files::same_folder;
use crate::agents::{AgentError, Resumption};
use crate::workspaces::OpenError;

/// Entries in a list when the client does not say.
const PAGE: usize = 20;
/// Paseo's own question for the title of a conversation begins like this.
const TITLE_QUESTION: &str = "Generate metadata for a coding agent based on the user prompt.";

/// Whether Paseo itself had this conversation to find a title for another one.
pub fn is_title_question(found: &Earlier) -> bool {
    let question = found.first_prompt.as_deref().unwrap_or_default();
    question.trim_start().starts_with(TITLE_QUESTION)
}

/// The conversations that a client can import. Fails if it asks for an impossible time.
pub async fn earlier(
    daemon: &Daemon,
    request: FetchRecentProviderSessionsRequestMessage,
) -> Result<SessionOutboundMessage, String> {
    let since = request.since.as_deref().filter(|since| !since.is_empty());
    let since = match since.map(str::parse::<jiff::Timestamp>) {
        Some(Err(_)) => return Err("Invalid recent provider sessions since".into()),
        since => since.and_then(Result::ok),
    };
    let since = since.map(|since| format!("{since:.3}"));
    let cwd = request.cwd.as_deref().filter(|cwd| !cwd.is_empty());
    let query = request.query.as_deref().map(str::trim);
    let query = query.filter(|query| !query.is_empty());
    let limit = request.limit.and_then(|limit| usize::try_from(limit).ok());
    let fits = |found: &Earlier| {
        cwd.is_none_or(|cwd| same_folder(cwd, &found.cwd))
            && since
                .as_ref()
                .is_none_or(|since| found.changed_at >= *since)
            && !is_title_question(found)
    };
    let providers = request.providers.as_deref();
    let limit = limit.unwrap_or(PAGE);
    let agents = &daemon.agents;
    let found = agents.earlier(providers, cwd, query, limit, fits).await;
    let known = agents.providers();
    let label = |id: &str| {
        known
            .get(id)
            .map_or_else(|| id.to_owned(), |provider| provider.about().label)
    };
    let entry = |(provider, found): (String, Earlier)| RecentProviderSessionDescriptorPayload {
        provider_label: label(&provider),
        provider_id: provider,
        provider_handle_id: found.id,
        cwd: found.cwd,
        title: found.title,
        first_prompt_preview: found.first_prompt,
        last_prompt_preview: found.last_prompt,
        last_activity_at: found.changed_at,
    };
    let error = |(provider, message): (String, String)| {
        FetchRecentProviderSessionsResponseMessagePayloadProviderErrorsItem { provider, message }
    };
    let errors: Vec<_> = found.errors.into_iter().map(error).collect();
    Ok(SessionOutboundMessage::FetchRecentProviderSessionsResponse(
        Box::new(FetchRecentProviderSessionsResponseMessage {
            r#type: Default::default(),
            payload: FetchRecentProviderSessionsResponseMessagePayload {
                request_id: request.request_id,
                entries: found.sessions.into_iter().map(entry).collect(),
                filtered_already_imported_count: i64::try_from(found.imported)
                    .ok()
                    .filter(|count| *count > 0),
                provider_errors: Some(errors).filter(|errors| !errors.is_empty()),
            },
        }),
    ))
}

#[derive(Debug, thiserror::Error)]
enum ImportError {
    #[error("Import requires providerId and providerHandleId")]
    NoSession,
    #[error("Import targets either workspaceId or a new workspace, not both")]
    TwoPlaces,
    #[error("Import requires cwd from the selected provider session")]
    NoFolder,
    #[error("Workspace not found: {0}")]
    NoWorkspace(String),
    #[error("Import cwd does not match workspace: {0}")]
    OtherWorkspace(String),
    #[error("{0}")]
    Agent(#[from] AgentError),
    #[error("{0}")]
    Workspace(#[from] OpenError),
}

/// Makes an agent that goes on with a conversation of another one, and says how that went.
pub async fn resume(
    daemon: &Daemon,
    request: ResumeAgentRequestMessage,
    outbox: &Outbox,
) -> Result<DaemonFrame, String> {
    let Some(handle) = request.handle else {
        let error = "Unable to resume agent: missing persistence handle";
        outbox.log(error).await;
        return Err(error.into());
    };
    let metadata = handle.metadata.unwrap_or_default().into_iter().collect();
    let session = Session {
        id: handle.session_id,
        native_handle: handle.native_handle.map(Value::from),
        metadata,
        ..Session::default()
    };
    let mut asked = Resumption {
        provider: handle.provider,
        session,
        cwd: None,
        title: None,
        config: Config::default(),
    };
    if let Some(wanted) = request.overrides {
        asked.cwd = wanted.cwd;
        asked.title = wanted.title.flatten();
        asked.config = Config {
            model: wanted.model,
            mode: wanted.mode_id,
            thinking: wanted.thinking_option_id,
            provider_options: options(wanted.feature_values, wanted.provider_options),
            instructions: wanted.system_prompt,
            tool_servers: tool_servers(wanted.mcp_servers),
            tool_policy: wanted.tool_policy.and_then(tool_policy),
        };
    }
    match daemon.agents.resume(asked).await {
        Ok((agent, rows)) => {
            let mut fields = Map::from_iter([("requestId".into(), request.request_id.into())]);
            fields.extend(resumed(agent, rows).map(|(name, value)| (name.into(), value)));
            Ok(status("agent_resumed", fields))
        }
        Err(error) => {
            let error = error.to_string();
            outbox
                .log(&format!("Failed to resume agent: {error}"))
                .await;
            Err(error)
        }
    }
}

fn resumed(agent: Agent, rows: usize) -> [(&'static str, Value); 3] {
    let shown = serde_json::to_value(describe_agent::agent(&agent));
    [
        ("agentId", agent.id.into()),
        ("timelineSize", rows.into()),
        ("agent", shown.unwrap_or_default()),
    ]
}

/// Makes an agent of a conversation, and says how that went.
pub async fn import(daemon: &Daemon, request: ImportAgentRequestMessage, outbox: &Outbox) {
    let request_id = Value::from(request.request_id.as_str());
    let answer = |what: &str, fields: Vec<(&str, Value)>| {
        let id = [("requestId", request_id.clone())];
        let fields = id.into_iter().chain(fields);
        let fields: Map<_, _> = fields.map(|(name, value)| (name.into(), value)).collect();
        status(what, fields)
    };
    match make(daemon, request, outbox).await {
        Ok((agent, rows)) => {
            let fields = resumed(agent, rows).into();
            outbox.frame(answer("agent_resumed", fields)).await;
        }
        Err(error) => {
            let words = error.to_string();
            let unclear = matches!(error, ImportError::NoSession | ImportError::TwoPlaces);
            let mut fields = vec![("error", words.as_str().into())];
            if !unclear {
                fields.push(("errorCode", "unknown".into()));
            }
            outbox.frame(answer("agent_create_failed", fields)).await;
            if !unclear {
                outbox
                    .log(&format!("Failed to import agent: {words}"))
                    .await;
            }
        }
    }
}

async fn make(
    daemon: &Daemon,
    request: ImportAgentRequestMessage,
    outbox: &Outbox,
) -> Result<(Agent, usize), ImportError> {
    let full = |text: &String| !text.is_empty();
    let provider = request.provider_id.or(request.provider).filter(full);
    let handle = request.provider_handle_id.or(request.session_id);
    let (Some(provider), Some(handle)) = (provider, handle.filter(full)) else {
        return Err(ImportError::NoSession);
    };
    let place = request.workspace_id.filter(full);
    let fresh = request.new_workspace == Some(true);
    if place.is_some() && fresh {
        return Err(ImportError::TwoPlaces);
    }
    let cwd = request.cwd.filter(full).ok_or(ImportError::NoFolder)?;
    let (agents, workspaces) = (&daemon.agents, &daemon.workspaces);
    let import = agents.read_past(&provider, &handle, &cwd).await?;
    let workspace = if let Some(id) = place {
        let found = workspaces.find(&id).await;
        let found = found.filter(|found| found.workspace.archived_at.is_none());
        let found = found.ok_or_else(|| ImportError::NoWorkspace(id.clone()))?;
        if !same_folder(&found.workspace.cwd, &cwd) {
            return Err(ImportError::OtherWorkspace(id));
        }
        id
    } else {
        let title = import.title.clone();
        let entry = if fresh {
            let wishes = Wishes {
                title,
                ..Wishes::default()
            };
            workspaces.create_beside(&cwd, wishes).await?
        } else {
            let opened = workspaces.open_titled(&cwd, title).await?;
            recoveries::with_agents(daemon, opened).await
        };
        workspaces.look(&entry.workspace.cwd, outbox.looker());
        entry.workspace.workspace_id
    };
    let labels = request.labels.into_iter().flatten();
    let plan = Plan {
        id: Uuid::new_v4().to_string(),
        cwd,
        workspace_id: Some(workspace),
        labels: labels.map(|(name, value)| (name, value.into())).collect(),
        ..Plan::default()
    };
    Ok(agents.import(import, plan).await?)
}
