//! Answers to requests about agents.

use std::time::Duration;

use futures_util::future::BoxFuture;
use paseo_core::agents::{Agent, Config, Plan};
use paseo_core::timeline::Part;
use paseo_protocol::{
    AgentActiveTurnBehavior, AgentCreateRequest, AgentCreateResponse, AgentCreateResponsePayload,
    AgentCreationUpdate, AgentPermissionResolvedMessage, AgentPermissionResolvedMessagePayload,
    AgentPermissionResponseMessage, AgentTimelineCursor, CancelAgentRequestMessage,
    CancelAgentResponseMessage, CancelAgentResponseMessagePayload, CreationSnapshot,
    CreationSnapshotFailedStage, CreationSnapshotKind, CreationSnapshotPhase,
    FetchAgentRequestMessage, FetchAgentResponseMessage, FetchAgentResponseMessagePayload,
    FetchAgentTimelineRequestMessage, FetchAgentTimelineRequestMessageDirection as Asked,
    FetchAgentTimelineResponseMessage, FetchAgentTimelineResponseMessagePayload,
    FetchAgentTimelineResponseMessagePayloadDirection as Direction,
    FetchAgentTimelineResponseMessagePayloadProjection,
    FetchAgentTimelineResponseMessagePayloadWindow, FetchAgentsRequestMessage,
    FetchAgentsRequestMessageFilter, FetchAgentsResponseMessage, FetchAgentsResponseMessagePayload,
    FetchAgentsResponseMessagePayloadEntriesItem, FetchAgentsResponseMessagePayloadPageInfo,
    SendAgentMessageRequest, SendAgentMessageResponseMessage,
    SendAgentMessageResponseMessagePayload, SessionOutboundMessage, WaitForFinishRequest,
    WaitForFinishResponseMessage, WaitForFinishResponseMessagePayload,
    WaitForFinishResponseMessagePayloadStatus, WorkspaceCreationUpdatePayload,
};
use serde_json::Value;

use super::describe_agent;
use super::outbox::{Outbox, placement};
use super::{Daemon, describe_agent as describe};
use crate::agents::{Order, Step, When, failure};

/// Entries in a page when the client does not say.
const PAGE: usize = 200;

/// Names a part of a request that the daemon does not have yet.
pub type Missing = &'static str;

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
) -> Result<SessionOutboundMessage, Missing> {
    let filter = request.filter.as_ref();
    first_missing(&[
        (request.sync.is_some(), "send only what changed"),
        (
            request.sort.is_some_and(|sort| !sort.is_empty()),
            "sort agents",
        ),
        (request.order.is_some(), "sort agents"),
        (
            request
                .page
                .as_ref()
                .is_some_and(|page| page.cursor.is_some()),
            "continue a list",
        ),
        (filter.is_some_and(|f| f.query.is_some()), "search agents"),
        (
            filter.is_some_and(|f| f.project_keys.is_some()),
            "list the agents of a project",
        ),
        (
            filter.is_some_and(|f| f.thinking_option_id.is_some()),
            "list agents by how they think",
        ),
        (
            filter.is_some_and(|f| f.archived_only == Some(true)),
            "archive agents",
        ),
    ])?;
    let mut agents = daemon.agents.all().await;
    if let Some(filter) = filter {
        agents.retain(|agent| wanted(filter, agent));
    }
    let total = agents.len();
    let limit = request
        .page
        .map_or(PAGE, |page| usize::try_from(page.limit).unwrap_or(0));
    let mut entries = vec![];
    for agent in agents.iter().take(limit) {
        entries.push(FetchAgentsResponseMessagePayloadEntriesItem {
            agent: describe::agent(agent),
            project: placement(&daemon.workspaces, agent.workspace_id.as_deref()).await,
            search_score: None,
            search_matches: None,
            sync_seq: None,
        });
    }
    Ok(SessionOutboundMessage::FetchAgentsResponse(Box::new(
        FetchAgentsResponseMessage {
            r#type: Default::default(),
            payload: FetchAgentsResponseMessagePayload {
                request_id: request.request_id,
                subscription_id: subscription.map(Some),
                page_info: FetchAgentsResponseMessagePayloadPageInfo {
                    next_cursor: None,
                    prev_cursor: None,
                    has_more: total > entries.len(),
                    total_count: i64::try_from(total).ok(),
                },
                entries,
                sync: None,
            },
        },
    )))
}

fn wanted(filter: &FetchAgentsRequestMessageFilter, agent: &Agent) -> bool {
    let labels = filter.labels.iter().flatten();
    let mut labels = labels.map(|(name, value)| (agent.labels.get(name), value));
    let status = describe::agent(agent).status;
    labels.all(|(has, value)| has.and_then(Value::as_str) == Some(value))
        && filter
            .workspace_id
            .as_ref()
            .is_none_or(|id| agent.workspace_id.as_ref() == Some(id))
        && filter.cwd.as_ref().is_none_or(|cwd| &agent.cwd == cwd)
        && filter
            .statuses
            .as_ref()
            .is_none_or(|statuses| statuses.contains(&status))
        && filter
            .requires_attention
            .is_none_or(|asks| asks == agent.attention().is_some())
}

pub async fn create(
    daemon: &Daemon,
    request: AgentCreateRequest,
    outbox: &Outbox,
) -> Result<SessionOutboundMessage, Missing> {
    let config = &request.config;
    first_missing(&[
        (
            request
                .initial_prompt
                .as_ref()
                .is_some_and(|text| !text.trim().is_empty()),
            "start an agent with a message",
        ),
        (
            request
                .images
                .as_ref()
                .is_some_and(|images| !images.is_empty()),
            "take images",
        ),
        (
            request
                .attachments
                .as_ref()
                .is_some_and(|files| !files.is_empty()),
            "take attachments",
        ),
        (
            request.output_schema.is_some(),
            "check the form of an answer",
        ),
        (
            request.git.is_some() || request.worktree_name.is_some() || request.worktree.is_some(),
            "make a worktree for an agent",
        ),
        (
            request.env.as_ref().is_some_and(|env| !env.is_empty()),
            "set variables for an agent",
        ),
        (
            request.caller_agent_id.is_some(),
            "let an agent start another",
        ),
        (request.auto_archive == Some(true), "archive agents"),
        (
            request.internal == Some(true) || request.background == Some(true),
            "hide agents",
        ),
        (
            config.system_prompt.is_some(),
            "set an agent's instructions",
        ),
        (
            config
                .mcp_servers
                .as_ref()
                .is_some_and(|servers| !servers.is_empty()),
            "give an agent tool servers",
        ),
        (config.tool_policy.is_some(), "approve tools in advance"),
        (
            config
                .feature_values
                .as_ref()
                .is_some_and(|values| !values.is_empty()),
            "set provider features",
        ),
    ])?;
    let request_id = request.request_id.clone();
    let follow = request.subscribe == Some(true);
    let progress = Progress {
        key: request
            .idempotency_key
            .clone()
            .unwrap_or_else(|| request_id.clone()),
        workspace_id: request.workspace_id.clone(),
    };
    let order = order(&request, progress.key.clone());
    let created_id = std::sync::OnceLock::new();
    let step = |step: Step| -> BoxFuture<'_, ()> {
        let snapshot = match step {
            Step::Accepted { agent_id } => {
                let _ = created_id.set(agent_id.clone());
                progress.at(CreationSnapshotPhase::Accepted, agent_id, None)
            }
            Step::Ready(agent) => progress.at(
                CreationSnapshotPhase::AgentReady,
                agent.id.clone(),
                Some(&agent),
            ),
        };
        Box::pin(async move {
            if follow {
                outbox.send(update(snapshot)).await;
            }
        })
    };
    let created = daemon.agents.create(order, &step).await;
    let (agent, error, creation) = match created {
        Ok(agent) => {
            let done = progress.at(
                CreationSnapshotPhase::Completed,
                agent.id.clone(),
                Some(&agent),
            );
            (Some(describe::agent(&agent)), None, Some(done))
        }
        Err(error) => {
            // Without an id the request was turned down before anything was created.
            let failed = created_id.get().cloned().map(|id| {
                let mut failed = progress.at(CreationSnapshotPhase::Failed, id, None);
                failed.error = Some(error.to_string());
                failed.failed_stage = Some(CreationSnapshotFailedStage::Agent);
                failed.outcome_unknown = Some(false);
                failed
            });
            (None, Some(error.to_string()), failed)
        }
    };
    if let Some(creation) = creation.clone().filter(|_| follow) {
        outbox.send(update(creation)).await;
    }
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

fn order(request: &AgentCreateRequest, key: String) -> Order {
    let config = &request.config;
    let mut identity = serde_json::to_value(request).unwrap_or_default();
    if let Some(fields) = identity.as_object_mut() {
        // These differ between two tries of the same creation.
        for name in ["requestId", "subscribe", "idempotencyKey"] {
            fields.remove(name);
        }
    }
    let title = config.title.clone().flatten();
    Order {
        key,
        request: identity,
        plan: Plan {
            id: request.agent_id.clone().unwrap_or_default(),
            provider: config.provider.clone(),
            cwd: config.cwd.clone(),
            workspace_id: request.workspace_id.clone(),
            title: title
                .map(|title| title.trim().to_owned())
                .filter(|title| !title.is_empty()),
            labels: request
                .labels
                .iter()
                .flatten()
                .map(|(name, value)| (name.clone(), Value::String(value.clone())))
                .collect(),
            metadata: request
                .metadata
                .clone()
                .unwrap_or_default()
                .into_iter()
                .collect(),
            config: Config {
                model: config.model.clone(),
                mode: config.mode_id.clone(),
                thinking: config.thinking_option_id.clone(),
                provider_options: config
                    .provider_options
                    .clone()
                    .map(|options| options.into_iter().collect()),
            },
        },
    }
}

struct Progress {
    key: String,
    workspace_id: Option<String>,
}

impl Progress {
    fn at(
        &self,
        phase: CreationSnapshotPhase,
        id: String,
        agent: Option<&Agent>,
    ) -> CreationSnapshot {
        CreationSnapshot {
            kind: CreationSnapshotKind::Agent,
            idempotency_key: self.key.clone(),
            revision: match phase {
                CreationSnapshotPhase::Accepted => 0,
                CreationSnapshotPhase::Completed => 2,
                _ => 1,
            },
            phase,
            workspace_id: self.workspace_id.clone(),
            agent_id: Some(id),
            workspace: None,
            agent: agent.map(describe::agent),
            error: None,
            setup_skipped_reason: None,
            error_code: None,
            failed_stage: None,
            outcome_unknown: None,
        }
    }
}

fn update(at: CreationSnapshot) -> SessionOutboundMessage {
    SessionOutboundMessage::AgentCreateUpdate(Box::new(AgentCreationUpdate {
        r#type: Default::default(),
        payload: WorkspaceCreationUpdatePayload {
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
            subscription_id: None,
        },
    }))
}

pub async fn send(
    daemon: &Daemon,
    request: SendAgentMessageRequest,
) -> Result<SessionOutboundMessage, Missing> {
    first_missing(&[
        (
            request
                .images
                .as_ref()
                .is_some_and(|images| !images.is_empty()),
            "take images",
        ),
        (
            request
                .attachments
                .as_ref()
                .is_some_and(|files| !files.is_empty()),
            "take attachments",
        ),
        (
            request.source_agent_id.is_some(),
            "pass messages between agents",
        ),
        (request.session_mode.is_some(), "change an agent's mode"),
    ])?;
    let when = match request.active_turn_behavior {
        Some(AgentActiveTurnBehavior::Queue) => When::Next,
        Some(AgentActiveTurnBehavior::Steer) => When::Now,
        Some(AgentActiveTurnBehavior::Interrupt) | None => When::Instead,
    };
    let message = request.message_id.as_deref();
    let sent = daemon
        .agents
        .send(&request.agent_id, &request.text, message, when)
        .await;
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
                agent_id: request.agent_id,
                accepted: error.is_none(),
                delivery_status: queued.map(|_| Default::default()),
                message_id: queued.map(|queued| queued.message_id.clone()),
                active_turn_behavior: queued.map(|_| AgentActiveTurnBehavior::Queue),
                guidance: queued.map(|queued| queued.guidance.clone()),
                error,
            },
        },
    )))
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

pub async fn finish(daemon: &Daemon, request: WaitForFinishRequest) -> SessionOutboundMessage {
    type Status = WaitForFinishResponseMessagePayloadStatus;
    let limit = request
        .timeout_ms
        .and_then(|limit| u64::try_from(limit).ok())
        .filter(|limit| *limit > 0)
        .map(Duration::from_millis);
    let (status, last, error, last_message) =
        match daemon.agents.finish(&request.agent_id, limit).await {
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
    let (agent, project, error) = match daemon.agents.get(&request.agent_id).await {
        Ok(agent) => {
            let place = placement(&daemon.workspaces, agent.workspace_id.as_deref()).await;
            (Some(describe::agent(&agent)), Some(place), None)
        }
        Err(error) => (None, None, Some(error.to_string())),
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

pub async fn timeline(
    daemon: &Daemon,
    request: FetchAgentTimelineRequestMessage,
) -> Result<SessionOutboundMessage, Missing> {
    first_missing(&[(request.whole_turns == Some(true), "read whole turns")])?;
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
        .read(&request.agent_id, part, epoch, limit)
        .await
    {
        Err(error) => payload.error = Some(error.to_string()),
        Ok(found) => {
            // Conversations are far shorter than the largest number.
            let number = |seq: u64| i64::try_from(seq).unwrap_or(i64::MAX);
            let cursor = |seq: Option<u64>| {
                seq.map(|seq| AgentTimelineCursor {
                    epoch: found.epoch.clone(),
                    seq: number(seq),
                })
            };
            payload.agent = Some(describe_agent::agent(&found.agent));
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
            // Nothing is rewound yet.
            payload.retirements = Some(vec![]);
            payload.active_segment_start_seq = Some(0);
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
