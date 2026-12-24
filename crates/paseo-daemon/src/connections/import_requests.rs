//! Answers to requests about conversations that a provider has from before.

use std::path::Path;

use paseo_core::agents::{Agent, Earlier, Plan};
use paseo_core::workspaces::Wishes;
use paseo_protocol::{
    ActivityLogMessage, ActivityLogPayload, ActivityLogPayloadType, DaemonFrame,
    FetchRecentProviderSessionsRequestMessage, FetchRecentProviderSessionsResponseMessage,
    FetchRecentProviderSessionsResponseMessagePayload,
    FetchRecentProviderSessionsResponseMessagePayloadProviderErrorsItem, ImportAgentRequestMessage,
    RecentProviderSessionDescriptorPayload, SessionOutboundMessage,
};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::server_info::{session, status};
use super::{Daemon, describe_agent};
use crate::agents::AgentError;
use crate::workspaces::OpenError;

/// Entries in a list when the client does not say.
const PAGE: usize = 20;
/// Paseo's own question for the title of a conversation begins like this.
const TITLE_QUESTION: &str = "Generate metadata for a coding agent based on the user prompt.";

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
        let question = found.first_prompt.as_deref().unwrap_or_default();
        cwd.is_none_or(|cwd| same_folder(cwd, &found.cwd))
            && since
                .as_ref()
                .is_none_or(|since| found.changed_at >= *since)
            && !question.starts_with(TITLE_QUESTION)
    };
    let providers = request.providers.as_deref();
    let limit = limit.unwrap_or(PAGE);
    let agents = &daemon.agents;
    let found = agents.earlier(providers, cwd, query, limit, fits).await;
    let labels = agents.providers();
    let label = |id: &str| {
        let mut labels = labels.iter();
        let known = labels.find(|(known, _)| *known == id);
        known.map_or_else(|| id.to_owned(), |(_, provider)| provider.about().label)
    };
    let entry = |(provider, found): (&str, Earlier)| RecentProviderSessionDescriptorPayload {
        provider_id: provider.into(),
        provider_label: label(provider),
        provider_handle_id: found.id,
        cwd: found.cwd,
        title: found.title,
        first_prompt_preview: found.first_prompt,
        last_prompt_preview: found.last_prompt,
        last_activity_at: found.changed_at,
    };
    let error = |(provider, message): (&str, String)| {
        FetchRecentProviderSessionsResponseMessagePayloadProviderErrorsItem {
            provider: provider.into(),
            message,
        }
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

fn same_folder(a: &str, b: &str) -> bool {
    let real = |path: &str| std::fs::canonicalize(path).unwrap_or_else(|_| Path::new(path).into());
    a == b || real(a) == real(b)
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

/// Makes an agent of a conversation, and says how that went.
pub async fn import(daemon: &Daemon, request: ImportAgentRequestMessage) -> Vec<DaemonFrame> {
    let request_id = Value::from(request.request_id.as_str());
    let answer = |what: &str, fields: Vec<(&str, Value)>| {
        let id = [("requestId", request_id.clone())];
        let fields = id.into_iter().chain(fields);
        let fields: Map<_, _> = fields.map(|(name, value)| (name.into(), value)).collect();
        status(what, fields)
    };
    match make(daemon, request).await {
        Ok((agent, rows)) => {
            let shown = serde_json::to_value(describe_agent::agent(&agent));
            let fields = vec![
                ("agentId", agent.id.into()),
                ("timelineSize", rows.into()),
                ("agent", shown.unwrap_or_default()),
            ];
            vec![answer("agent_resumed", fields)]
        }
        Err(error) => {
            let words = error.to_string();
            let unclear = matches!(error, ImportError::NoSession | ImportError::TwoPlaces);
            let mut fields = vec![("error", words.as_str().into())];
            if unclear {
                return vec![answer("agent_create_failed", fields)];
            }
            fields.push(("errorCode", "unknown".into()));
            vec![
                answer("agent_create_failed", fields),
                session(SessionOutboundMessage::ActivityLog(Box::new(
                    ActivityLogMessage {
                        r#type: Default::default(),
                        payload: ActivityLogPayload {
                            id: Uuid::new_v4().to_string(),
                            timestamp: format!("{:.3}", jiff::Timestamp::now()),
                            r#type: ActivityLogPayloadType::Error,
                            content: format!("Failed to import agent: {words}"),
                            metadata: None,
                            subscription_id: None,
                        },
                    },
                ))),
            ]
        }
    }
}

async fn make(
    daemon: &Daemon,
    request: ImportAgentRequestMessage,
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
            workspaces.create(&cwd, wishes).await?
        } else {
            workspaces.open_titled(&cwd, title).await?
        };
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
