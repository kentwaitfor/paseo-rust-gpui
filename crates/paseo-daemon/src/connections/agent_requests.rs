//! Answers to requests about agents.

use crate::adapters::uploads::Words;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use paseo_core::agents::letters::{self, Sender};
use paseo_core::agents::mailbox::Haste;
use paseo_core::agents::{
    Agent, Config, NoAgent, Plan, Reach, Target, ToolPolicy, ToolRef, ToolServers, Visibility,
    title_from,
};
use paseo_core::search::{Closeness, Search};
use paseo_core::timeline::{End, Finder, Item, Part, items_until, retell};
use paseo_core::workspaces::{Project, Wishes, Workspace};
use paseo_protocol::{
    AgentActiveTurnBehavior, AgentAttachment, AgentAttachmentText,
    AgentBackgroundWorkListRequestMessage, AgentBackgroundWorkListResponseMessage,
    AgentBackgroundWorkListResponseMessagePayload, AgentBackgroundWorkStopRequestMessage,
    AgentBackgroundWorkStopResponseMessage, AgentBackgroundWorkStopResponseMessagePayload,
    AgentCreateRequest, AgentCreateResponse, AgentCreateResponsePayload, AgentCreationUpdate,
    AgentForkContextRequestMessage, AgentForkContextResponseMessage,
    AgentForkContextResponseMessagePayload, AgentPermissionResolvedMessage,
    AgentPermissionResolvedMessagePayload, AgentPermissionResponseMessage,
    AgentProviderSwitchRequest, AgentProviderSwitchRequestActiveTurnBehavior,
    AgentProviderSwitchResponseMessage, AgentProviderSwitchResponseMessagePayload, AgentRewindMode,
    AgentRewindRequestMessage, AgentRewindResponseMessage, AgentRewindResponseMessagePayload,
    AgentSnapshotPayload, AgentTimelineCursor, AgentTimelineListPromptsRequestMessage,
    AgentTimelineListPromptsResponseMessage, AgentTimelineListPromptsResponseMessagePayload,
    AgentTimelineListPromptsResponseMessagePayloadPromptsItem, AgentTimelineSearchRequestMessage,
    AgentTimelineSearchResponseMessage, AgentTimelineSearchResponseMessagePayload,
    AgentTimelineSearchResponseMessagePayloadLocationsItem as Place,
    AgentTimelineSearchResponseMessagePayloadLocationsItemRole as Role, CancelAgentRequestMessage,
    CancelAgentResponseMessage, CancelAgentResponseMessagePayload, ClearAgentAttentionMessage,
    ClearAgentAttentionMessageAgentId, ClearAgentAttentionResponseMessage,
    ClearAgentAttentionResponseMessagePayload, ClearAgentAttentionResponseMessagePayloadAgentId,
    CreateAgentRequestMessage, CreationSnapshot, CreationSnapshotKind, CreationSnapshotPhase,
    FetchAgentHistoryRequestMessage, FetchAgentHistoryResponseMessage,
    FetchAgentHistoryResponseMessagePayload, FetchAgentRequestMessage, FetchAgentResponseMessage,
    FetchAgentResponseMessagePayload, FetchAgentTimelineRequestMessage,
    FetchAgentTimelineRequestMessageDirection as Asked, FetchAgentTimelineResponseMessage,
    FetchAgentTimelineResponseMessagePayload,
    FetchAgentTimelineResponseMessagePayloadDirection as Direction,
    FetchAgentTimelineResponseMessagePayloadProjection,
    FetchAgentTimelineResponseMessagePayloadWindow, FetchAgentsRequestMessage,
    FetchAgentsRequestMessageFilter, FetchAgentsRequestMessageOrder,
    FetchAgentsRequestMessageSortItemKey, FetchAgentsResponseMessagePayload,
    FetchAgentsResponseMessagePayloadEntriesItem, FetchAgentsResponseMessagePayloadPageInfo,
    SendAgentMessageRequest, SendAgentMessageRequestImagesItem, SendAgentMessageResponseMessage,
    SendAgentMessageResponseMessagePayload, SessionOutboundMessage, WaitForFinishRequest,
    WaitForFinishResponseMessage, WaitForFinishResponseMessagePayload,
    WaitForFinishResponseMessagePayloadStatus, WorkspaceCreateRequest,
    WorkspaceCreateRequestSource, WorkspaceCreateResponse, WorkspaceCreateResponsePayload,
    WorkspaceCreationUpdate, WorkspaceCreationUpdatePayload,
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::creations::{FirstMessage, Location, NewAgent, NewWorkspace, Order, Said};
use super::describe_agent;
use super::naming::{self, Namer};
use super::order::{self, Basis, By, CursorError, Rank, Sorting, Way, Window};
use super::outbox::{Outbox, placement};
use super::provider_requests::Form;
use super::server_info::status;
use super::{Daemon, describe_agent as describe};
use crate::agents::{AgentError, Reading, SwitchError, When, failure};
use crate::providers::Extent;
use crate::terminal_worker::Newer;
use crate::workspaces::Entry;

/// Entries in a page when the client does not say.
const PAGE: usize = 200;

/// Names a part of a request that the daemon does not have yet.
pub type Missing = &'static str;

#[derive(Debug, thiserror::Error)]
pub enum ListError {
    #[error("This daemon cannot {0} yet")]
    Missing(Missing),
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{0}")]
    Cursor(#[from] CursorError),
    /// A later Paseo has the terminals.
    #[error(transparent)]
    Terminals(#[from] Newer),
}

impl From<Missing> for ListError {
    fn from(missing: Missing) -> Self {
        Self::Missing(missing)
    }
}

fn first_missing(parts: &[(bool, Missing)]) -> Result<(), Missing> {
    match parts.iter().find(|(asked, _)| *asked) {
        Some((_, name)) => Err(name),
        None => Ok(()),
    }
}

pub async fn list(
    daemon: &Daemon,
    request: FetchAgentsRequestMessage,
    subscription: Option<String>,
    form: Form,
) -> Result<FetchAgentsResponseMessagePayload, ListError> {
    let agents = placed(daemon).await;
    find(daemon, agents, request, None, subscription, form).await
}

/// Agents for another agent, also those that no client sees because their workspace is gone.
pub async fn list_for_agent(
    daemon: &Daemon,
    request: FetchAgentsRequestMessage,
) -> Result<FetchAgentsResponseMessagePayload, ListError> {
    let agents = daemon.agents.all(true).await;
    find(daemon, agents, request, None, None, Form::default()).await
}

/// All agents whose workspace is there, also the archived ones.
async fn placed(daemon: &Daemon) -> Vec<Agent> {
    let places = daemon.workspaces.all().await;
    let mut agents = daemon.agents.all(true).await;
    agents.retain(|agent| {
        let workspace = agent.workspace_id.as_ref();
        workspace.is_some_and(|id| places.contains(id))
    });
    agents
}

/// Agents in an order, also the archived ones unless the client does not want them.
pub async fn history(
    daemon: &Daemon,
    request: FetchAgentHistoryRequestMessage,
    form: Form,
) -> Result<FetchAgentHistoryResponseMessage, ListError> {
    let search = request.search.as_deref().and_then(Search::new);
    // Both requests have the same fields, except for a few that only one of them has.
    let mut asked = json!(request);
    asked["type"] = json!("fetch_agents_request");
    if asked["filter"]["includeArchived"].is_null() {
        asked["filter"]["includeArchived"] = json!(true);
    }
    if asked["sort"].as_array().is_none_or(Vec::is_empty) {
        asked["sort"] = json!([{ "key": "updated_at", "direction": "desc" }]);
    }
    let asked = serde_json::from_value(asked);
    let asked =
        asked.map_err(|_| ListError::Invalid("Invalid request for the history of agents"))?;
    let agents = placed(daemon).await;
    let found = find(daemon, agents, asked, search, None, form).await?;
    let mut page_info = found.page_info;
    page_info.total_count = None;
    Ok(FetchAgentHistoryResponseMessage {
        r#type: Default::default(),
        payload: FetchAgentHistoryResponseMessagePayload {
            request_id: found.request_id,
            entries: found.entries,
            page_info,
            search_truncated: None,
        },
    })
}

/// Whether an agent has the name that is looked for, or its workspace, branch or project. Within
/// one workspace only the agent's own name counts, because the others are the same for all.
async fn is_found(daemon: &Daemon, search: &Search, one_workspace: bool, agent: &Agent) -> bool {
    let title = agent.title.as_deref().unwrap_or_default();
    let workspace = agent.workspace_id.as_deref().filter(|_| !one_workspace);
    let entry = match workspace {
        Some(id) => daemon.workspaces.find(id).await,
        None => None,
    };
    let Some(entry) = entry else {
        return search.finds(&[title]);
    };
    let project = entry.project.as_ref().map(Project::name);
    search.finds(&[
        entry.workspace.name(),
        title,
        entry.workspace.branch.as_deref().unwrap_or_default(),
        project.unwrap_or_default(),
    ])
}

async fn find(
    daemon: &Daemon,
    mut agents: Vec<Agent>,
    request: FetchAgentsRequestMessage,
    search: Option<Search>,
    subscription: Option<String>,
    form: Form,
) -> Result<FetchAgentsResponseMessagePayload, ListError> {
    let filter = request.filter.as_ref();
    agents.retain(|agent| fits(daemon, filter, agent));
    if request.scope.is_some() {
        agents = active(daemon, agents).await;
    }
    let reach = reach(&request, form);
    let hidden = daemon.workspaces.hidden().await;
    agents.retain(|agent| {
        let workspace = agent.workspace_id.as_ref();
        let hidden = workspace.is_some_and(|id| hidden.contains(id));
        reach.has(agent.visibility, hidden)
    });
    if let Some(search) = search {
        let one_workspace = filter.is_some_and(|filter| filter.workspace_id.is_some());
        let mut found = vec![];
        for agent in agents {
            if is_found(daemon, &search, one_workspace, &agent).await {
                found.push(agent);
            }
        }
        agents = found;
    }
    let mut found = vec![];
    for agent in agents {
        let workspace = match (looks_further(filter), agent.workspace_id.as_deref()) {
            (true, Some(id)) => daemon.workspaces.find(id).await,
            _ => None,
        };
        if let Some(closeness) = closeness(filter, &agent, workspace.as_ref()) {
            found.push((closeness, agent));
        }
    }
    let window = window(request.page.map(|page| (page.limit, page.cursor)));
    let sort = request.sort.unwrap_or_default();
    let query = filter.and_then(|filter| filter.query.as_deref());
    let query = query.map(str::trim).filter(|query| !query.is_empty());
    let need = request.order == Some(FetchAgentsRequestMessageOrder::Attention);
    let page = match (sort.is_empty(), query) {
        (true, Some(query)) => {
            let rows = found.into_iter();
            let rows = rows.map(|(how, agent)| (Rank::of_agent_found(&agent, how), agent));
            order::page(&Basis::Search(query.into()), rows.collect(), &window)?
        }
        (true, None) if need => {
            let rows = found.into_iter();
            let rows = rows.map(|(_, agent)| (Rank::of_agent_by_need(&agent), agent));
            order::page(&Basis::Need, rows.collect(), &window)?
        }
        (unsorted, _) => {
            let newest = By {
                key: FetchAgentsRequestMessageSortItemKey::UpdatedAt,
                way: Way::Desc,
            };
            let sort = sort.iter().map(By::from);
            let sorting = Sorting::new(sort.chain(unsorted.then_some(newest)));
            let rows = found.into_iter().map(|(_, agent)| agent);
            sorting.page(rows.collect(), &window)?
        }
    };
    let mut entries = vec![];
    for agent in &page.rows {
        entries.push(entry(daemon, agent).await);
    }
    Ok(FetchAgentsResponseMessagePayload {
        request_id: request.request_id,
        subscription_id: subscription.map(Some),
        page_info: FetchAgentsResponseMessagePayloadPageInfo {
            next_cursor: page.next,
            prev_cursor: window.cursor,
            has_more: page.has_more,
            total_count: i64::try_from(page.total).ok(),
        },
        entries,
        sync: None,
    })
}

/// The page that a client asked for, or the first one.
pub fn window(asked: Option<(i64, Option<String>)>) -> Window {
    let (limit, cursor) = asked.map_or((PAGE, None), |(limit, cursor)| {
        (usize::try_from(limit).unwrap_or(0), cursor)
    });
    Window { limit, cursor }
}

/// Whether a filter asks for something that only the agent's workspace can tell.
pub fn looks_further(filter: Option<&FetchAgentsRequestMessageFilter>) -> bool {
    filter.is_some_and(|filter| filter.query.is_some() || filter.project_keys.is_some())
}

/// How well an agent fits the names and projects that a client looks for. `None` if it does not.
pub fn closeness(
    filter: Option<&FetchAgentsRequestMessageFilter>,
    agent: &Agent,
    workspace: Option<&Entry>,
) -> Option<Closeness> {
    let project = workspace.and_then(|entry| entry.project.as_ref());
    let wanted = filter.and_then(|filter| filter.project_keys.as_ref());
    let mut wanted = wanted
        .into_iter()
        .flatten()
        .filter(|key| !key.trim().is_empty())
        .peekable();
    if wanted.peek().is_some()
        && !wanted.any(|key| project.is_some_and(|one| one.project_id == *key))
    {
        return None;
    }
    let query = filter.and_then(|filter| filter.query.as_deref());
    let Some(search) = query.and_then(Search::new) else {
        return Some(Closeness::Word);
    };
    let model = agent.session.model.as_ref().or(agent.config.model.as_ref());
    let model = model.map(|model| (model, format!("{}/{model}", agent.provider)));
    let (model, whole) = model
        .as_ref()
        .map_or(("", ""), |(name, whole)| (name, whole));
    let workspace = workspace.map(|entry| &entry.workspace);
    search.closeness(&[
        agent.title.as_deref().unwrap_or_default(),
        &agent.id,
        &agent.cwd,
        workspace.map(Workspace::name).unwrap_or_default(),
        workspace
            .and_then(|workspace| workspace.branch.as_deref())
            .unwrap_or_default(),
        project.map(Project::name).unwrap_or_default(),
        &agent.provider,
        model,
        whole,
    ])
}

/// An agent in a list.
pub async fn entry(daemon: &Daemon, agent: &Agent) -> FetchAgentsResponseMessagePayloadEntriesItem {
    FetchAgentsResponseMessagePayloadEntriesItem {
        agent: describe::agent(agent),
        project: placement(&daemon.workspaces, agent.workspace_id.as_deref()).await,
        search_score: None,
        search_matches: None,
        sync_seq: None,
    }
}

/// What the client wants to see of the background.
pub fn reach(request: &FetchAgentsRequestMessage, form: Form) -> Reach {
    let filter = request.filter.as_ref();
    let asked = request.include_background == Some(true)
        || filter.is_some_and(|filter| filter.include_background == Some(true));
    match (asked, form.background) {
        (false, _) => Reach::Nothing,
        (true, false) => Reach::Workspaces,
        (true, true) => Reach::Everything,
    }
}

/// The agents whose workspace is not archived.
pub async fn active(daemon: &Daemon, mut agents: Vec<Agent>) -> Vec<Agent> {
    let active = daemon.workspaces.active().await;
    agents.retain(|agent| {
        let workspace = agent.workspace_id.as_ref();
        workspace.is_some_and(|id| active.contains(id))
    });
    agents
}

/// Whether a client with this filter wants the agent, wherever that is.
pub fn fits(
    daemon: &Daemon,
    filter: Option<&FetchAgentsRequestMessageFilter>,
    agent: &Agent,
) -> bool {
    let archived = agent.archived_at.is_some();
    let internal = agent.visibility == Visibility::Internal;
    let Some(filter) = filter else {
        return !internal && !archived;
    };
    let kept = match filter.archived_only {
        Some(true) => archived,
        _ => !archived || filter.include_archived == Some(true),
    };
    !internal && kept && wanted(daemon, filter, agent)
}

fn wanted(daemon: &Daemon, filter: &FetchAgentsRequestMessageFilter, agent: &Agent) -> bool {
    let within = |folder: &String| {
        let folder = folder.trim();
        folder.is_empty() || Path::new(&agent.cwd).starts_with(daemon.workspaces.absolute(folder))
    };
    let labels = filter.labels.iter().flatten();
    let mut labels = labels.map(|(name, value)| (agent.labels.get(name), value));
    let described = describe::agent(agent);
    let status = described.status;
    let known = |option: Option<Option<String>>| {
        let option = option.flatten().map(|option| option.trim().to_owned());
        option.filter(|option| !option.is_empty())
    };
    let thinks = known(described.effective_thinking_option_id);
    let place = filter.workspace_id.as_deref().map(str::trim);
    labels.all(|(has, value)| has.and_then(Value::as_str) == Some(value))
        && place
            .filter(|id| !id.is_empty())
            .is_none_or(|id| agent.workspace_id.as_deref() == Some(id))
        && (filter.thinking_option_id.is_none()
            || known(filter.thinking_option_id.clone()) == thinks)
        && filter.cwd.as_ref().is_none_or(within)
        && !(filter.exclude_subagents == Some(true) && agent.parent().is_some())
        && filter
            .statuses
            .as_ref()
            .is_none_or(|statuses| statuses.is_empty() || statuses.contains(&status))
        && filter
            .requires_attention
            .is_none_or(|asks| asks == agent.attention().is_some())
}

/// Names what a new agent needs and the daemon does not have yet.
fn check_agent(request: &AgentCreateRequest) -> Result<(), Missing> {
    first_missing(&[
        (request.worktree.is_some(), "make a worktree for an agent"),
        (
            request.env.as_ref().is_some_and(|env| !env.is_empty()),
            "set variables for an agent",
        ),
        (request.auto_archive == Some(true), "archive agents"),
    ])
}

pub async fn create(
    daemon: &Arc<Daemon>,
    request: AgentCreateRequest,
    outbox: &Outbox,
) -> Result<SessionOutboundMessage, Missing> {
    check_agent(&request)?;
    let request_id = request.request_id.clone();
    let follow = request.subscribe == Some(true);
    let key = request.idempotency_key.clone();
    let mut asked = serde_json::to_value(&request).unwrap_or_default();
    forget_the_try(&mut asked);
    let agent = new_agent(request);
    let order = Order {
        key: key.unwrap_or_else(|| request_id.clone()),
        request: asked,
        workspace: None,
        namer: namer(daemon, outbox, &agent),
        agent: Some(agent),
    };
    let tell = |snapshot: CreationSnapshot| -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if follow {
                outbox.send(creation_update(snapshot, None)).await;
            }
        })
    };
    let created = daemon.creations.create(daemon.makers(), order, &tell).await;
    let (agent, error, creation) = match created {
        Ok(at) if at.phase == CreationSnapshotPhase::Completed => {
            (at.agent.clone(), None, Some(at))
        }
        Ok(at) => (None, at.error.clone(), Some(at)),
        // The request was turned down before anything was tried.
        Err(error) => (None, Some(error.to_string()), None),
    };
    Ok(SessionOutboundMessage::AgentCreateResponse(Box::new(
        AgentCreateResponse {
            r#type: Default::default(),
            payload: AgentCreateResponsePayload {
                request_id,
                agent,
                error,
                creation,
            },
        },
    )))
}

/// Makes an agent for an older client, which gets the answer as a status. Only a request with a key can be repeated without making a
/// second agent.
pub async fn create_as_before(
    daemon: &Arc<Daemon>,
    request: CreateAgentRequestMessage,
    outbox: &Outbox,
) -> Result<(), Missing> {
    let request_id = Value::from(&*request.request_id);
    let made = match create_and_describe(daemon, request, outbox).await {
        Ok(agent) => Ok((agent.id.clone(), serde_json::to_value(agent))),
        Err(NotMade::Missing(missing)) => return Err(missing),
        Err(NotMade::Failed { error, code }) => Err((error, code)),
    };
    match made {
        Ok((id, agent)) => {
            let fields = json!({
                "agentId": id,
                "requestId": request_id,
                "agent": agent.unwrap_or_default(),
            });
            outbox.frame(status("agent_created", object(fields))).await;
        }
        Err((error, code)) => {
            tracing::error!(error, "an agent was not created");
            let fields = json!({ "requestId": request_id, "error": error, "errorCode": code });
            let failed = status("agent_create_failed", object(fields));
            outbox.frame(failed).await;
            outbox
                .log(&format!("Failed to create agent: {error}"))
                .await;
        }
    }
    Ok(())
}

fn object(fields: Value) -> Map<String, Value> {
    match fields {
        Value::Object(fields) => fields,
        _ => Map::new(),
    }
}

/// Why an older client did not get an agent.
enum NotMade {
    Missing(Missing),
    Failed { error: String, code: String },
}

impl NotMade {
    fn because(error: impl ToString) -> Self {
        Self::Failed {
            error: error.to_string(),
            code: "unknown".into(),
        }
    }
}

async fn create_and_describe(
    daemon: &Arc<Daemon>,
    request: CreateAgentRequestMessage,
    outbox: &Outbox,
) -> Result<AgentSnapshotPayload, NotMade> {
    let key = request.idempotency_key.clone();
    if key.is_some() && request.initial_prompt.is_some() {
        return Err(NotMade::because(
            "Idempotent creation requires sending the initial prompt separately",
        ));
    }
    // The newer request has all fields of the older one.
    let mut fields = serde_json::to_value(request).unwrap_or_default();
    fields["type"] = "agent.create.request".into();
    let request: AgentCreateRequest = serde_json::from_value(fields).map_err(NotMade::because)?;
    check_agent(&request).map_err(NotMade::Missing)?;
    let mut asked = serde_json::to_value(&request).unwrap_or_default();
    forget_the_try(&mut asked);
    let again = key.is_some();
    let agent = new_agent(request);
    let order = Order {
        key: key.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        request: asked,
        workspace: None,
        namer: namer(daemon, outbox, &agent),
        agent: Some(agent),
    };
    let nobody = |_: CreationSnapshot| -> BoxFuture<'_, ()> { Box::pin(async {}) };
    let made = daemon.creations.create(daemon.makers(), order, &nobody);
    let made = made.await.map_err(NotMade::because)?;
    let failed = |error: Option<String>, code: Option<String>| NotMade::Failed {
        error: error.unwrap_or_else(|| "Agent creation failed".into()),
        code: code.unwrap_or_else(|| "unknown".into()),
    };
    if made.error.is_some() {
        return Err(failed(made.error, made.error_code));
    }
    let Some(agent) = made.agent else {
        return Err(failed(None, None));
    };
    if !again {
        return Ok(agent);
    }
    // The agent may have changed since it was made.
    let now = daemon.agents.get(&agent.id).await;
    let now = now.map_err(|_| NotMade::because("Previously created agent no longer exists"))?;
    Ok(describe_agent::agent(&now))
}

/// Removes what differs between two tries of the same creation.
pub fn forget_the_try(request: &mut Value) {
    if let Some(fields) = request.as_object_mut() {
        for name in ["requestId", "subscribe", "idempotencyKey"] {
            fields.remove(name);
        }
    }
}

const OLD_PLACEMENT: &str = "Legacy git/worktreeName agent placement was removed. Use createWorkspace({ source, agent, idempotencyKey }) to create a workspace with an agent, or create the workspace first and pass workspaceId.";
const INTERNAL: &str =
    "Public internal agents were removed; create a background workspace instead.";
const INTERNAL_WORKSPACE: &str =
    "Public internal workspaces were removed; use background workspace creation.";
const BACKGROUND_OF_AGENT: &str = "Configure background on the workspace, not its initial agent.";

fn new_agent(request: AgentCreateRequest) -> NewAgent {
    let config = request.config;
    let text = request.initial_prompt.unwrap_or_default().trim().to_owned();
    let named = config.title.flatten().map(|title| title.trim().to_owned());
    let title = named.filter(|title| !title.is_empty());
    let passing_title = title_from(&text);
    let words = words(text, request.images, request.attachments);
    let refused = if request.git.is_some() || request.worktree_name.is_some() {
        Some(OLD_PLACEMENT)
    } else {
        (request.internal == Some(true)).then_some(INTERNAL)
    };
    NewAgent {
        refused,
        plan: Plan {
            id: request.agent_id.unwrap_or_default(),
            provider: config.provider,
            cwd: config.cwd,
            workspace_id: request.workspace_id,
            title,
            passing_title,
            labels: request
                .labels
                .into_iter()
                .flatten()
                .map(|(name, value)| (name, Value::String(value)))
                .collect(),
            metadata: request.metadata.unwrap_or_default().into_iter().collect(),
            config: Config {
                model: config.model,
                mode: config.mode_id,
                thinking: config.thinking_option_id,
                provider_options: options(config.feature_values, config.provider_options),
                instructions: config.system_prompt.filter(|text| !text.is_empty()),
                tool_servers: tool_servers(config.mcp_servers),
                tool_policy: config.tool_policy.and_then(tool_policy),
            },
            visibility: Visibility::Shown,
        },
        background: request.background,
        caller: request.caller_agent_id.filter(|id| !id.is_empty()),
        message: (!words.is_empty()).then(|| FirstMessage {
            id: request
                .client_message_id
                .filter(|id| !id.trim().is_empty())
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            words: Said::Sent(words),
            form: request
                .output_schema
                .and_then(|form| serde_json::to_value(form).ok()),
        }),
    }
}

/// The protocol and the daemon have the same form for them.
pub fn tool_servers<T: Serialize>(servers: Option<IndexMap<String, T>>) -> Option<ToolServers> {
    let servers = servers?.into_iter().filter_map(|(name, server)| {
        let server = serde_json::to_value(server).and_then(serde_json::from_value);
        Some((name, server.ok()?))
    });
    Some(servers.collect())
}

/// See [`tool_servers`]. Paseo removes spaces around the names.
pub fn tool_policy(policy: impl Serialize) -> Option<ToolPolicy> {
    let policy = serde_json::to_value(policy).and_then(serde_json::from_value);
    let mut policy: ToolPolicy = policy.ok()?;
    for approved in &mut policy.preapproved {
        match approved {
            ToolRef::Mcp { server, tool } => {
                *server = server.trim().into();
                *tool = tool.trim().into();
            }
            ToolRef::Tool { name } => *name = name.trim().into(),
        }
    }
    Some(policy)
}

/// The agent that the user looks at.
pub fn on_screen(outbox: &Outbox) -> Option<String> {
    outbox.presence().and_then(|presence| presence.agent)
}

/// Names the workspace that is made for an agent, unless it has no first message.
fn namer(daemon: &Arc<Daemon>, outbox: &Outbox, agent: &NewAgent) -> Option<Namer> {
    let Some(FirstMessage {
        words: Said::Sent(words),
        ..
    }) = &agent.message
    else {
        return None;
    };
    let plan = &agent.plan;
    let agent = Some((&*plan.provider, &plan.config));
    Some(naming::after(daemon, on_screen(outbox), words, agent))
}

fn words(
    text: String,
    images: Option<Vec<SendAgentMessageRequestImagesItem>>,
    attachments: Option<Vec<AgentAttachment>>,
) -> Words {
    let images = images.unwrap_or_default().into_iter();
    let attachments = attachments.unwrap_or_default().into_iter();
    Words {
        text,
        pictures: images.map(|image| (image.mime_type, image.data)).collect(),
        attached: attachments
            .filter_map(|one| serde_json::to_value(one).ok())
            .collect(),
    }
}

/// What a message that waits has besides its text.
pub fn attachments(attached: Vec<Value>) -> Option<Vec<AgentAttachment>> {
    let known = attached.into_iter().map(serde_json::from_value);
    let known: Vec<_> = known.filter_map(Result::ok).collect();
    (!known.is_empty()).then_some(known)
}

/// Older clients name some of the options in another field. What `own` says about the same option
/// wins.
pub fn options(
    older: Option<IndexMap<String, Value>>,
    own: Option<IndexMap<String, Value>>,
) -> Option<Map<String, Value>> {
    let older = older.filter(|options| !options.is_empty());
    if older.is_none() && own.is_none() {
        return None;
    }
    let both = older.into_iter().chain(own).flatten();
    Some(both.collect())
}

/// Makes a workspace, and an agent in it if the client wants one.
pub async fn create_workspace(
    daemon: &Arc<Daemon>,
    request: WorkspaceCreateRequest,
    outbox: &Outbox,
) -> Result<SessionOutboundMessage, Missing> {
    let hidden = request.agent.as_ref().and_then(|agent| agent.background);
    let refused = if request.internal == Some(true) {
        Some(INTERNAL_WORKSPACE)
    } else {
        hidden.map(|_| BACKGROUND_OF_AGENT)
    };
    let agent = request.agent.as_ref().map(|agent| {
        let mut fields = serde_json::to_value(agent)?;
        fields["type"] = "agent.create.request".into();
        fields["requestId"] = Value::from(&*request.request_id);
        // Both messages describe an agent with the same fields.
        serde_json::from_value::<AgentCreateRequest>(fields)
    });
    let agent = agent.transpose().map_err(|error| {
        tracing::error!(%error, "an agent for a workspace cannot be read");
        "read this agent"
    })?;
    if let Some(agent) = &agent {
        check_agent(agent)?;
    }
    let mut asked = serde_json::to_value(&request).unwrap_or_default();
    forget_the_try(&mut asked);
    let (place, project) = match request.source {
        WorkspaceCreateRequestSource::Directory(source) => {
            (Location::There(source.path), source.project_id)
        }
        WorkspaceCreateRequestSource::ManagedDirectory(_) => (Location::NewFolder, None),
        WorkspaceCreateRequestSource::Worktree(source) => {
            let project = source.project_id.clone();
            (
                Location::NewWorktree(super::requests::worktree(*source)?),
                project,
            )
        }
    };
    let agent = agent.map(new_agent);
    let first = request.first_agent_context.map(|first| {
        let text = first.prompt.unwrap_or_default().trim().to_owned();
        words(text, None, first.attachments)
    });
    let prompt = match &agent {
        Some(agent) => agent
            .message
            .as_ref()
            .map(|message| message.words.text().to_owned()),
        None => first.as_ref().map(|first| first.text.clone()),
    };
    let named = request.title.map(|title| title.trim().to_owned());
    let title = named.filter(|title| !title.is_empty());
    let namer = match (&title, &agent, &first) {
        // The user's own title stays.
        (Some(_), ..) | (_, None, None) => None,
        (_, Some(agent), _) => namer(daemon, outbox, agent),
        (_, None, Some(first)) => Some(naming::after(daemon, on_screen(outbox), first, None)),
    };
    let follow = request.subscribe == Some(true);
    let order = Order {
        key: request
            .idempotency_key
            .unwrap_or_else(|| request.request_id.clone()),
        request: asked,
        workspace: Some(NewWorkspace {
            place,
            wishes: Wishes {
                id: request.workspace_id,
                title: title.or_else(|| title_from(prompt.as_deref()?)),
                project,
                metadata: request.metadata.unwrap_or_default().into_iter().collect(),
                background: request.background,
                parent: None,
            },
            refused,
            caller: request.caller_agent_id.filter(|id| !id.is_empty()),
        }),
        agent,
        namer,
    };
    let tell = |snapshot: CreationSnapshot| -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if follow {
                outbox.send(creation_update(snapshot, None)).await;
            }
        })
    };
    let created = daemon.creations.create(daemon.makers(), order, &tell).await;
    let (creation, error, error_code) = match created {
        Ok(at) => (Some(at.clone()), at.error, at.error_code),
        Err(error) => (None, Some(error.to_string()), Some(error.code().into())),
    };
    let made = creation.as_ref();
    let payload = WorkspaceCreateResponsePayload {
        agent: made.and_then(|at| at.agent.clone()),
        workspace: made.and_then(|at| at.workspace.clone()),
        creation,
        setup_terminal_id: None,
        setup_skipped_reason: None,
        error,
        error_code,
        request_id: request.request_id,
    };
    Ok(SessionOutboundMessage::WorkspaceCreateResponse(Box::new(
        WorkspaceCreateResponse {
            r#type: Default::default(),
            payload,
        },
    )))
}

/// How far a creation came, for the client that asked for it or for one with a subscription.
pub fn creation_update(
    at: CreationSnapshot,
    subscription_id: Option<String>,
) -> SessionOutboundMessage {
    let kind = at.kind;
    let payload = WorkspaceCreationUpdatePayload {
        kind: at.kind,
        idempotency_key: at.idempotency_key,
        revision: at.revision,
        phase: at.phase,
        workspace_id: at.workspace_id,
        agent_id: at.agent_id,
        workspace: at.workspace,
        agent: at.agent,
        error: at.error,
        setup_skipped_reason: at.setup_skipped_reason,
        error_code: at.error_code,
        failed_stage: at.failed_stage,
        outcome_unknown: at.outcome_unknown,
        subscription_id,
    };
    match kind {
        CreationSnapshotKind::Workspace => {
            SessionOutboundMessage::WorkspaceCreateUpdate(Box::new(WorkspaceCreationUpdate {
                r#type: Default::default(),
                payload,
            }))
        }
        CreationSnapshotKind::Agent => {
            SessionOutboundMessage::AgentCreateUpdate(Box::new(AgentCreationUpdate {
                r#type: Default::default(),
                payload,
            }))
        }
    }
}

/// How a message that waits gets to the agent, in the protocol's words.
pub fn behavior(haste: Option<Haste>) -> AgentActiveTurnBehavior {
    match haste {
        None => AgentActiveTurnBehavior::Queue,
        Some(Haste::Join) => AgentActiveTurnBehavior::Steer,
        Some(Haste::Replace) => AgentActiveTurnBehavior::Interrupt,
    }
}

/// `steers` says whether the client knows that an agent's message can join a turn. An older one
/// means a message that waits.
pub async fn send(
    daemon: &Daemon,
    request: SendAgentMessageRequest,
    steers: bool,
) -> Result<SessionOutboundMessage, Missing> {
    first_missing(&[(request.session_mode.is_some(), "change an agent's mode")])?;
    let from_agent = request.source_agent_id.is_some();
    let when = match request.active_turn_behavior {
        Some(AgentActiveTurnBehavior::Queue) => When::Next,
        Some(AgentActiveTurnBehavior::Interrupt) => When::Instead,
        _ if from_agent && !steers => When::Next,
        Some(AgentActiveTurnBehavior::Steer) => When::Now,
        None if from_agent => When::Now,
        None => When::Instead,
    };
    let words = words(request.text, request.images, request.attachments);
    let message = request.message_id.as_deref();
    let agents = &daemon.agents;
    let sender = match (request.source_agent_id, request.source_agent_server_id) {
        (Some(agent), None) => Some(agents.sender(&agent).await),
        (Some(agent), server) => Some(Sender::Agent(letters::From {
            agent,
            server,
            title: None,
        })),
        (None, _) => None,
    };
    let (agent_id, sent) = match agents.named(&request.agent_id).await {
        Ok(id) => {
            let sent = agents.send_from(&id, words, sender, message, when).await;
            (id, sent)
        }
        Err(error) => (request.agent_id, Err(error)),
    };
    let (queued, error) = match sent {
        Ok(queued) => (queued, None),
        Err(error) => (None, Some(error.to_string())),
    };
    let queued = queued.as_ref();
    Ok(SessionOutboundMessage::SendAgentMessageResponse(Box::new(
        SendAgentMessageResponseMessage {
            r#type: Default::default(),
            payload: SendAgentMessageResponseMessagePayload {
                request_id: request.request_id,
                agent_id,
                accepted: error.is_none(),
                delivery_status: queued.map(|_| Default::default()),
                message_id: queued.map(|queued| queued.message_id.clone()),
                active_turn_behavior: queued.map(|queued| behavior(queued.haste)),
                guidance: queued.map(|queued| queued.guidance.into()),
                error,
            },
        },
    )))
}

/// Moves an agent to another provider with a message.
pub async fn switch(
    daemon: &Daemon,
    request: AgentProviderSwitchRequest,
) -> SessionOutboundMessage {
    let agents = &daemon.agents;
    let target = Target {
        provider: request.provider,
        model: request.model.flatten(),
        mode: request.mode_id.flatten(),
        thinking: request.thinking_option_id.flatten(),
        options: request
            .provider_options
            .map(|options| options.into_iter().collect()),
    };
    let words = words(request.text, request.images, request.attachments);
    let when = match request.active_turn_behavior {
        Some(AgentProviderSwitchRequestActiveTurnBehavior::Queue) => When::Next,
        _ => When::Instead,
    };
    let message = &request.message_id;
    let (agent_id, sent) = match agents.named(&request.agent_id).await {
        Ok(id) => {
            let sent = agents.switch(&id, words, target, message, when).await;
            (id, sent)
        }
        Err(error) => (request.agent_id, Err(error)),
    };
    // A first turn that did not begin leaves the agent with the new provider.
    let moved = matches!(
        &sent,
        Ok(_) | Err(AgentError::Switch(SwitchError::NotStarted(_)))
    );
    let agent = match moved {
        true => agents.get(&agent_id).await.ok(),
        false => None,
    };
    let (queued, error) = match sent {
        Ok(queued) => (queued, None),
        Err(error) => (None, Some(error.to_string())),
    };
    SessionOutboundMessage::AgentProviderSwitchResponse(Box::new(
        AgentProviderSwitchResponseMessage {
            r#type: Default::default(),
            payload: AgentProviderSwitchResponseMessagePayload {
                request_id: request.request_id,
                agent_id,
                accepted: error.is_none(),
                agent: agent.as_ref().map(describe::agent),
                error,
                delivery_status: queued.as_ref().map(|_| Default::default()),
                message_id: queued.map(|queued| queued.message_id),
            },
        },
    ))
}

/// Lists what goes on in the background of an agent.
pub async fn background_work(
    daemon: &Daemon,
    request: AgentBackgroundWorkListRequestMessage,
) -> SessionOutboundMessage {
    let (items, error) = match daemon.agents.get(&request.agent_id).await {
        Ok(agent) => match agent.background() {
            Some(items) => (describe_agent::background(items), None),
            None => (
                vec![],
                Some("Background work inventory is unavailable".into()),
            ),
        },
        Err(_) => {
            let error = AgentError::UnknownAgent(request.agent_id.clone());
            (vec![], Some(error.to_string()))
        }
    };
    SessionOutboundMessage::AgentBackgroundWorkListResponse(Box::new(
        AgentBackgroundWorkListResponseMessage {
            r#type: Default::default(),
            payload: AgentBackgroundWorkListResponseMessagePayload {
                request_id: request.request_id,
                agent_id: request.agent_id,
                items,
                error,
            },
        },
    ))
}

/// Stops one thing that goes on in the background of an agent.
pub async fn stop_work(
    daemon: &Daemon,
    request: AgentBackgroundWorkStopRequestMessage,
) -> SessionOutboundMessage {
    let AgentBackgroundWorkStopRequestMessage {
        agent_id,
        item_id,
        stop_token,
        request_id,
        ..
    } = request;
    let stopped = daemon.agents.stop_work(&agent_id, &item_id, &stop_token);
    let error = stopped.await.err().map(|error| error.to_string());
    SessionOutboundMessage::AgentBackgroundWorkStopResponse(Box::new(
        AgentBackgroundWorkStopResponseMessage {
            r#type: Default::default(),
            payload: AgentBackgroundWorkStopResponseMessagePayload {
                request_id,
                agent_id,
                item_id,
                error,
            },
        },
    ))
}

/// `None` if the client does not want an answer.
pub async fn cancel(
    daemon: &Daemon,
    request: CancelAgentRequestMessage,
) -> Option<SessionOutboundMessage> {
    let canceled = daemon.agents.cancel(&request.agent_id).await;
    if let Err(error) = &canceled {
        tracing::warn!(%error, agent = request.agent_id, "an agent could not be stopped");
    }
    let agent = daemon.agents.get(&request.agent_id).await.ok();
    let payload = CancelAgentResponseMessagePayload {
        request_id: request.request_id?,
        agent_id: request.agent_id,
        agent: agent.as_ref().map(describe::agent),
        error: Some(canceled.err().map(|error| error.to_string())),
    };
    Some(SessionOutboundMessage::CancelAgentResponse(Box::new(
        CancelAgentResponseMessage {
            r#type: Default::default(),
            payload,
        },
    )))
}

/// `by` is the connection that asks.
pub async fn rewind(
    daemon: &Daemon,
    request: AgentRewindRequestMessage,
    by: Uuid,
) -> SessionOutboundMessage {
    let extent = match request.mode {
        AgentRewindMode::Conversation => Extent::Conversation,
        AgentRewindMode::Files => Extent::Files,
        AgentRewindMode::Both => Extent::Both,
    };
    let agents = &daemon.agents;
    let done = agents.rewind(&request.agent_id, &request.message_id, extent, Some(by));
    let error = done.await.err().map(|error| error.to_string());
    SessionOutboundMessage::AgentRewindResponse(Box::new(AgentRewindResponseMessage {
        r#type: Default::default(),
        payload: AgentRewindResponseMessagePayload {
            request_id: request.request_id,
            agent_id: request.agent_id,
            ok: error.is_none(),
            error,
        },
    }))
}

pub async fn answer(
    daemon: &Daemon,
    request: AgentPermissionResponseMessage,
) -> Result<SessionOutboundMessage, String> {
    let answer = describe::same_form(&request.response).map_err(|error| error.to_string())?;
    let answered = daemon
        .agents
        .answer(&request.agent_id, &request.request_id, &answer)
        .await;
    answered.map_err(|error| error.to_string())?;
    Ok(SessionOutboundMessage::AgentPermissionResolved(Box::new(
        AgentPermissionResolvedMessage {
            r#type: Default::default(),
            payload: AgentPermissionResolvedMessagePayload {
                subscription_id: None,
                agent_id: request.agent_id,
                request_id: request.request_id,
                resolution: request.response,
            },
        },
    )))
}

/// How long the news of an agent's end waits for the other clients.
const OTHERS: Duration = Duration::from_millis(100);

pub async fn finish(daemon: &Daemon, request: WaitForFinishRequest) -> SessionOutboundMessage {
    type Status = WaitForFinishResponseMessagePayloadStatus;
    let limit = request
        .timeout_ms
        .and_then(|limit| u64::try_from(limit).ok())
        .filter(|limit| *limit > 0)
        .map(Duration::from_millis);
    let agents = &daemon.agents;
    let finished = match agents.named(&request.agent_id).await {
        Ok(id) => agents.finish(&id, limit).await,
        Err(error) => Err(error),
    };
    // Who hears of the end may ask another client about it, so the others hear it first. One that
    // does not listen holds nobody up.
    let _ = tokio::time::timeout(OTHERS, daemon.updates.told()).await;
    let (status, last, error, last_message) = match finished {
        Err(error) => (Status::Error, None, Some(error.to_string()), None),
        Ok(finish) => {
            let failed = failure(&finish.agent).filter(|_| !finish.timed_out);
            let status = match &failed {
                _ if finish.timed_out => Status::Timeout,
                _ if !finish.agent.requests().is_empty() => Status::Permission,
                Some(_) => Status::Error,
                None => Status::Idle,
            };
            let message = finish.last_message.filter(|_| !finish.timed_out);
            (
                status,
                Some(describe::agent(&finish.agent)),
                failed,
                message,
            )
        }
    };
    SessionOutboundMessage::WaitForFinishResponse(Box::new(WaitForFinishResponseMessage {
        r#type: Default::default(),
        payload: WaitForFinishResponseMessagePayload {
            request_id: request.request_id,
            status,
            r#final: last,
            error,
            last_message,
        },
    }))
}

pub async fn fetch(daemon: &Daemon, request: FetchAgentRequestMessage) -> SessionOutboundMessage {
    let agents = &daemon.agents;
    let found = match agents.named(&request.agent_id).await {
        Ok(id) => agents.get(&id).await,
        Err(error) => Err(error),
    };
    let (agent, project, error) = match found {
        Ok(agent) => {
            let place = placement(&daemon.workspaces, agent.workspace_id.as_deref()).await;
            (Some(describe::agent(&agent)), Some(place), None)
        }
        // An unknown agent is no error here. Clients say in their own words that there is none.
        Err(AgentError::NotFound(_) | AgentError::Unnamed(NoAgent::Unknown(_))) => {
            (None, Some(None), None)
        }
        Err(error) => (None, Some(None), Some(error.to_string())),
    };
    SessionOutboundMessage::FetchAgentResponse(Box::new(FetchAgentResponseMessage {
        r#type: Default::default(),
        payload: FetchAgentResponseMessagePayload {
            request_id: request.request_id,
            agent,
            project,
            error,
        },
    }))
}

/// The user's messages in a conversation, for a list to jump from.
pub async fn prompts(
    daemon: &Daemon,
    request: AgentTimelineListPromptsRequestMessage,
    rewinds: bool,
) -> SessionOutboundMessage {
    let found = daemon.agents.look(&request.agent_id, |_, history| {
        let prompts = history.prompts().into_iter();
        let prompts = prompts.map(|(seq, at, preview)| {
            AgentTimelineListPromptsResponseMessagePayloadPromptsItem {
                seq: i64::try_from(seq).unwrap_or(i64::MAX),
                timestamp: at.to_owned(),
                preview,
            }
        });
        (history.epoch_for(rewinds), prompts.collect())
    });
    let ((epoch, prompts), error) = match found.await {
        Ok(found) => (found, None),
        Err(error) => ((String::new(), vec![]), Some(error.to_string())),
    };
    SessionOutboundMessage::AgentTimelineListPromptsResponse(Box::new(
        AgentTimelineListPromptsResponseMessage {
            r#type: Default::default(),
            payload: AgentTimelineListPromptsResponseMessagePayload {
                request_id: request.request_id,
                agent_id: request.agent_id,
                epoch,
                prompts,
                error,
            },
        },
    ))
}

/// Places in one answer. The client asks for more from the last one.
const MOST_PLACES: usize = 200;

/// Where somebody's words are in a conversation.
pub async fn search(
    daemon: &Daemon,
    request: AgentTimelineSearchRequestMessage,
    rewinds: bool,
) -> SessionOutboundMessage {
    let after = request.cursor.unwrap_or(0);
    // Copied, so that the agent can go on during a long search.
    let messages = daemon.agents.look(&request.agent_id, |_, history| {
        let messages = history.entries().iter().filter_map(|entry| {
            let seq = i64::try_from(entry.seq_end).ok()?;
            let is_message = matches!(
                entry.item,
                Item::UserMessage { .. } | Item::AssistantMessage { .. }
            );
            (is_message && seq > after).then(|| (seq, entry.item.clone()))
        });
        (history.epoch_for(rewinds), messages.collect::<Vec<_>>())
    });
    let found = match (messages.await, Finder::new(&request.query)) {
        (Ok((epoch, messages)), Some(finder)) => {
            tokio::task::spawn_blocking(move || (epoch, places(&finder, messages)))
                .await
                .map_err(|error| error.to_string())
        }
        (Ok((epoch, _)), None) => Ok((epoch, vec![])),
        (Err(error), _) => Err(error.to_string()),
    };
    let ((epoch, mut locations), error) = match found {
        Ok(found) => (found, None),
        Err(error) => ((String::new(), vec![]), Some(error)),
    };
    let has_more = locations.len() > MOST_PLACES;
    locations.truncate(MOST_PLACES);
    let last = locations.last().map(|place| place.seq);
    SessionOutboundMessage::AgentTimelineSearchResponse(Box::new(
        AgentTimelineSearchResponseMessage {
            r#type: Default::default(),
            payload: AgentTimelineSearchResponseMessagePayload {
                request_id: request.request_id,
                agent_id: request.agent_id,
                epoch,
                locations,
                next_cursor: last.filter(|_| has_more),
                error,
            },
        },
    ))
}

/// The conversation as text that the user can give to another agent.
pub async fn copy_history(
    daemon: &Daemon,
    request: AgentForkContextRequestMessage,
    rewinds: bool,
) -> SessionOutboundMessage {
    let message = request.boundary_message_id.as_deref().map(str::trim);
    let message = message.filter(|id| !id.is_empty());
    let cursor = request.boundary_cursor.as_ref();
    let copied = daemon.agents.look(&request.agent_id, |agent, history| {
        const GONE: &str = "Selected timeline position is no longer available.";
        let (end, missing) = match (cursor, message) {
            (Some(cursor), _) if cursor.epoch != history.epoch_for(rewinds) => {
                return Err(GONE.into());
            }
            (Some(cursor), _) => (
                End::Row(u64::try_from(cursor.seq).map_err(|_| GONE.to_owned())?),
                GONE,
            ),
            (None, Some(id)) => (
                End::Message(id),
                "Selected assistant message is no longer available.",
            ),
            (None, None) => (End::Now, GONE),
        };
        let items = items_until(history, end).ok_or(missing)?;
        let text = retell(&items, agent.title.as_deref(), &agent.cwd);
        Ok::<_, String>((text, items.len()))
    });
    let copied = copied.await.unwrap_or_else(|error| Err(error.to_string()));
    let (attachment, item_count, message, error) = match copied {
        Ok((text, count)) => {
            let attachment = AgentAttachmentText {
                r#type: Default::default(),
                mime_type: Default::default(),
                context_kind: Some("chat_history".into()),
                title: Some(Some("Chat history".into())),
                text,
                external_resource: None,
            };
            let count = i64::try_from(count).unwrap_or(i64::MAX);
            (Some(attachment), count, message.map(Into::into), None)
        }
        Err(error) => (None, 0, request.boundary_message_id, Some(error)),
    };
    SessionOutboundMessage::AgentForkContextResponse(Box::new(AgentForkContextResponseMessage {
        r#type: Default::default(),
        payload: AgentForkContextResponseMessagePayload {
            request_id: request.request_id,
            agent_id: request.agent_id,
            attachment,
            item_count,
            boundary_message_id: message,
            boundary_cursor: Some(request.boundary_cursor),
            error,
        },
    }))
}

/// One more than an answer holds, to tell whether there are more.
fn places(finder: &Finder, messages: Vec<(i64, Item)>) -> Vec<Place> {
    let places = messages.into_iter().filter_map(|(seq, item)| {
        let (role, count) = match item {
            Item::UserMessage { text, .. } => (Role::User, finder.count(&text.replace('\r', ""))),
            Item::AssistantMessage { text, .. } => {
                (Role::Assistant, finder.count_shown(&text.replace('\r', "")))
            }
            _ => return None,
        };
        let count = i64::try_from(count).ok().filter(|&count| count > 0)?;
        Some(Place {
            seq,
            role,
            count: Some(count),
        })
    });
    places.take(MOST_PLACES + 1).collect()
}

/// Notes that the user has seen some agents. `None` if the client does not want an answer, and
/// also if there is no such agent, as in Paseo.
pub async fn seen(
    daemon: &Daemon,
    request: ClearAgentAttentionMessage,
) -> Option<SessionOutboundMessage> {
    type Ids = ClearAgentAttentionMessageAgentId;
    type Answered = ClearAgentAttentionResponseMessagePayloadAgentId;
    let (ids, agent_id) = match request.agent_id {
        Ids::Text(id) => (vec![id.clone()], Answered::Text(id)),
        Ids::List(ids) => (ids.clone(), Answered::List(ids)),
    };
    let agents = match daemon.agents.seen(&ids).await {
        Ok(agents) => agents,
        Err(error) => {
            tracing::warn!(%error, "an agent could not be marked as read");
            return None;
        }
    };
    let payload = ClearAgentAttentionResponseMessagePayload {
        request_id: request.request_id?,
        agent_id,
        agents: agents.iter().map(describe::agent).collect(),
    };
    Some(SessionOutboundMessage::ClearAgentAttentionResponse(
        Box::new(ClearAgentAttentionResponseMessage {
            r#type: Default::default(),
            payload,
        }),
    ))
}

pub async fn timeline(
    daemon: &Daemon,
    request: FetchAgentTimelineRequestMessage,
    rewinds: bool,
) -> Result<SessionOutboundMessage, Missing> {
    let seq = request
        .cursor
        .as_ref()
        .map(|cursor| u64::try_from(cursor.seq).unwrap_or(0));
    let asked = request.direction.unwrap_or(if seq.is_some() {
        Asked::After
    } else {
        Asked::Tail
    });
    let (direction, part) = match asked {
        Asked::Tail => (Direction::Tail, Part::Latest),
        Asked::After => (Direction::After, Part::After(seq.unwrap_or(0))),
        Asked::Before => (Direction::Before, Part::Before(seq.unwrap_or(u64::MAX))),
    };
    let epoch = request.cursor.as_ref().map(|cursor| cursor.epoch.as_str());
    let limit = request
        .limit
        .map_or(PAGE, |limit| usize::try_from(limit).unwrap_or(0));
    let mut payload = FetchAgentTimelineResponseMessagePayload {
        request_id: request.request_id,
        agent_id: request.agent_id.clone(),
        agent: None,
        direction,
        projection: FetchAgentTimelineResponseMessagePayloadProjection::Projected,
        epoch: String::new(),
        reset: false,
        stale_cursor: false,
        gap: false,
        window: FetchAgentTimelineResponseMessagePayloadWindow {
            min_seq: 0,
            max_seq: 0,
            next_seq: 0,
        },
        start_cursor: None,
        end_cursor: None,
        has_older: false,
        has_newer: false,
        merge_window: request.merge_window.filter(|merge| *merge),
        entries: vec![],
        retirements: None,
        active_segment_start_seq: None,
        error: None,
    };
    match daemon
        .agents
        .read(
            &request.agent_id,
            part,
            epoch,
            limit,
            request.whole_turns == Some(true),
            rewinds,
        )
        .await
    {
        Err(error) => payload.error = Some(error.to_string()),
        Ok(Reading { agent, page: found }) => {
            // Conversations are far shorter than the largest number.
            let number = |seq: u64| i64::try_from(seq).unwrap_or(i64::MAX);
            let cursor = |seq: Option<u64>| {
                seq.map(|seq| AgentTimelineCursor {
                    epoch: found.epoch.clone(),
                    seq: number(seq),
                })
            };
            payload.agent = Some(describe_agent::agent(&agent));
            payload.reset = found.stale || found.gap;
            payload.stale_cursor = found.stale;
            payload.gap = found.gap;
            payload.window = FetchAgentTimelineResponseMessagePayloadWindow {
                min_seq: i64::from(found.next_seq > 1),
                max_seq: number(found.next_seq - 1),
                next_seq: number(found.next_seq),
            };
            payload.start_cursor = cursor(found.start_seq);
            payload.end_cursor = cursor(found.end_seq);
            payload.has_older = found.has_older;
            payload.has_newer = found.has_newer;
            let retirements = found.retirements.iter().map(describe_agent::same_form);
            payload.retirements = rewinds.then(|| retirements.filter_map(Result::ok).collect());
            payload.active_segment_start_seq = Some(number(found.segment_start));
            match found.entries.iter().map(describe_agent::entry).collect() {
                Ok(entries) => payload.entries = entries,
                Err(error) => {
                    tracing::error!(%error, "a conversation does not fit the protocol");
                    payload.error = Some("The conversation cannot be read".into());
                }
            }
            payload.epoch = found.epoch;
        }
    }
    Ok(SessionOutboundMessage::FetchAgentTimelineResponse(
        Box::new(FetchAgentTimelineResponseMessage {
            r#type: Default::default(),
            payload,
        }),
    ))
}
