//! Agents and their conversations in the form that clients read.

use paseo_core::agents::{
    Agent, Capabilities, Going, Mode, Outcome, Reason, Setting, Status, Usage, Visibility, notices,
};
use paseo_core::timeline::{Entry, Metric, epoch_for};
use paseo_protocol::{
    AgentAttentionRequiredMessage, AgentAttentionRequiredMessagePayload,
    AgentAttentionRequiredMessagePayloadNotification,
    AgentAttentionRequiredMessagePayloadNotificationData,
    AgentAttentionRequiredMessagePayloadNotificationDataReason,
    AgentAttentionRequiredMessagePayloadReason, AgentBackgroundWorkItem,
    AgentBackgroundWorkSummary, AgentFeature, AgentMetric, AgentMetricTone, AgentMode,
    AgentPermissionRequestMessage, AgentPermissionRequestMessagePayload,
    AgentPermissionResolvedMessage, AgentPermissionResolvedMessagePayload, AgentSnapshotPayload,
    AgentSnapshotPayloadActiveTurn, AgentSnapshotPayloadAttentionReason,
    AgentSnapshotPayloadCapabilities, AgentSnapshotPayloadLastUsage,
    AgentSnapshotPayloadRuntimeInfo, AgentStatus, AgentStreamEventPayload,
    AgentStreamEventPayloadAttentionRequired, AgentStreamEventPayloadAttentionRequiredNotification,
    AgentStreamEventPayloadAttentionRequiredNotificationData,
    AgentStreamEventPayloadAttentionRequiredNotificationDataReason,
    AgentStreamEventPayloadAttentionRequiredReason, AgentStreamEventPayloadPermissionRequested,
    AgentStreamEventPayloadPermissionResolved, AgentStreamEventPayloadThreadStarted,
    AgentStreamEventPayloadTimeline, AgentStreamEventPayloadTurnCanceled,
    AgentStreamEventPayloadTurnCompleted, AgentStreamEventPayloadTurnFailed,
    AgentStreamEventPayloadTurnStarted, AgentStreamMessage, AgentStreamMessagePayload,
    AgentTimelineEntryPayload, Number, ResumeAgentRequestMessageHandle, SessionOutboundMessage,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::updates::{News, Notice, Stream};

/// What goes on in the background, for a client.
pub fn background<'a>(items: impl IntoIterator<Item = &'a Going>) -> Vec<AgentBackgroundWorkItem> {
    let item = |Going { work, since, stop }: &Going| AgentBackgroundWorkItem {
        id: work.id.clone(),
        kind: work.kind.clone(),
        description: work.description.clone(),
        command: work.command.clone(),
        started_at: since.clone(),
        can_stop: work.can_stop.then_some(true),
        stop_token: stop.clone(),
    };
    items.into_iter().map(item).collect()
}

pub fn agent(agent: &Agent) -> AgentSnapshotPayload {
    let requests = agent.requests().iter().filter_map(|request| {
        same_form(request)
            .inspect_err(|error| tracing::error!(%error, "a request does not fit the protocol"))
            .ok()
    });
    let session = &agent.session;
    let attention = agent.attention();
    let starting = agent.status() == Status::Initializing;
    let closed = agent.status() == Status::Closed;
    let hidden = agent.visibility == Visibility::Internal || agent.archived_at.is_some();
    let waiting = (!hidden).then(|| agent.waits_for());
    let waiting = waiting.and_then(|count| i64::try_from(count).ok());
    AgentSnapshotPayload {
        id: agent.id.clone(),
        provider: agent.provider.clone(),
        cwd: agent.cwd.clone(),
        workspace_id: agent.workspace_id.clone(),
        model: agent.config.model.clone(),
        features: Some(features(&session.settings, &agent.options)),
        options: Some(agent.options.clone().into_iter().collect()),
        controls: Some(
            session
                .settings
                .iter()
                .filter_map(|setting| same_form(setting).ok())
                .collect(),
        ),
        thinking_option_id: Some(agent.config.thinking.clone()),
        effective_thinking_option_id: Some(
            session.thinking.clone().or(agent.config.thinking.clone()),
        ),
        created_at: agent.created_at.clone(),
        updated_at: agent.updated_at.clone(),
        last_user_message_at: agent.last_user_message_at.clone(),
        status: match agent.status() {
            Status::Initializing => AgentStatus::Initializing,
            Status::Idle => AgentStatus::Idle,
            Status::Running => AgentStatus::Running,
            Status::Error => AgentStatus::Error,
            Status::Closed => AgentStatus::Closed,
        },
        background_work: agent.background().filter(|_| !hidden).map(|all| {
            let count = |number: usize| i64::try_from(number).unwrap_or(i64::MAX);
            let heartbeats = agent.heartbeats();
            let some = |number: usize| (heartbeats > 0).then(|| count(number));
            AgentBackgroundWorkSummary {
                count: count(all.len()),
                running_count: some(all.len() - heartbeats),
                heartbeat_count: some(heartbeats),
            }
        }),
        waiting_on: waiting,
        local_waiting_on: waiting,
        active_turn: (!closed).then(|| {
            agent.turn().map(|turn| AgentSnapshotPayloadActiveTurn {
                turn_id: turn.id.clone(),
                started_at: Some(turn.started_at.clone()),
            })
        }),
        next_turn_pending: agent.next_turn().then_some(true),
        capabilities: AgentSnapshotPayloadCapabilities {
            // Nobody can say this while the provider is closed.
            supports_session_listing: (!closed).then_some(session.capabilities.session_list),
            ..capabilities(session.capabilities)
        },
        // The provider's modes are only known once it is ready.
        current_mode_id: session.mode.clone().filter(|_| !starting),
        available_modes: if starting {
            vec![]
        } else {
            session.modes.iter().map(mode).collect()
        },
        pending_permissions: requests.collect(),
        persistence: Some((!session.id.is_empty()).then(|| {
            ResumeAgentRequestMessageHandle {
                provider: agent.provider.clone(),
                session_id: session.id.clone(),
                native_handle: session
                    .native_handle
                    .as_ref()
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                metadata: shown(&session.metadata),
            }
        })),
        runtime_info: Some(AgentSnapshotPayloadRuntimeInfo {
            provider: agent.provider.clone(),
            session_id: Some(session.id.clone()).filter(|id| !id.is_empty()),
            model: Some(session.model.clone()),
            thinking_option_id: (session.thinking.is_some() || !session.thinking_left_out)
                .then(|| session.thinking.clone()),
            mode_id: (!session.mode_left_out).then(|| session.mode.clone()),
            extra: (!session.facts.is_empty()).then(|| session.facts.clone().into_iter().collect()),
        }),
        usage_scope_key: session.usage_scope.as_ref().map(|scope| {
            let model = agent.config.model.as_ref().or(session.model.as_ref());
            format!("{scope}:{}", model.map_or("", String::as_str))
        }),
        last_usage: agent.usage.map(usage),
        session_metrics: (!agent.metrics.is_empty()).then(|| metrics(&agent.metrics)),
        last_error: agent.last_error.clone(),
        title: agent.title.clone(),
        labels: Some(
            agent
                .labels
                .iter()
                .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
                .collect(),
        ),
        metadata: Some(agent.metadata.clone().into_iter().collect()),
        requires_attention: Some(attention.is_some()),
        attention_reason: Some(attention.map(|attention| match attention.reason {
            Reason::Finished => AgentSnapshotPayloadAttentionReason::Finished,
            Reason::Error => AgentSnapshotPayloadAttentionReason::Error,
            Reason::Permission => AgentSnapshotPayloadAttentionReason::Permission,
        })),
        attention_timestamp: Some(attention.map(|attention| attention.since.clone())),
        archived_at: Some(agent.archived_at.clone()),
        provider_unavailable: agent.provider_missing.then_some(true),
        internal: (agent.visibility == Visibility::Internal).then_some(true),
        background: (agent.visibility == Visibility::Background).then_some(true),
    }
}

/// What is saved with a conversation, without what is only for the daemon.
fn shown<T: FromIterator<(String, Value)>>(saved: &Map<String, Value>) -> Option<T> {
    const PRIVATE: [&str; 5] = [
        "mcpServers",
        "pluginAppendSystemPrompt",
        "daemonAppendSystemPrompt",
        "paseoInstructionReceipt",
        "claudePromptSnapshot",
    ];
    let shown = saved
        .iter()
        .filter(|(name, _)| !PRIVATE.contains(&name.as_str()));
    let mut shown = shown.peekable();
    shown.peek()?;
    Some(
        shown
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
    )
}

/// The settings again, with their values, in the form that older clients read.
pub fn features(settings: &[Setting], options: &Map<String, Value>) -> Vec<AgentFeature> {
    let feature = |setting: &Setting| {
        let mut form = serde_json::to_value(setting).ok()?;
        let fields = form.as_object_mut()?;
        let id = fields.remove("key")?;
        let default = fields.remove("defaultValue");
        if let Some(choices) = fields.remove("choices") {
            let choices = choices.as_array()?.iter().map(|choice| {
                let mut option = json!({ "id": choice["value"], "label": choice["label"] });
                if Some(&choice["value"]) == default.as_ref() {
                    option["isDefault"] = true.into();
                }
                option
            });
            fields.insert("options".into(), choices.collect());
        }
        let chosen = options.get(setting.key());
        fields.insert("value".into(), setting.value(chosen));
        fields.insert("id".into(), id);
        serde_json::from_value(form).ok()
    };
    settings.iter().filter_map(feature).collect()
}

fn capabilities(can: Capabilities) -> AgentSnapshotPayloadCapabilities {
    AgentSnapshotPayloadCapabilities {
        supports_streaming: can.streaming,
        supports_session_persistence: can.saved_sessions,
        supports_session_listing: Some(can.session_list),
        supports_dynamic_modes: can.changing_modes,
        supports_mcp_servers: can.mcp_servers,
        supports_reasoning_stream: can.reasoning,
        supports_tool_invocations: can.tools,
        supports_rewind_conversation: Some(can.rewind_conversation),
        supports_rewind_files: Some(can.rewind_files),
        supports_rewind_both: Some(can.rewind_both),
        extra: [
            ("supportsAppendSystemPrompt", can.added_instructions),
            ("supportsHttpMcpServers", can.web_servers),
        ]
        .into_iter()
        .filter_map(|(name, can)| Some((name.into(), can?.into())))
        .collect(),
    }
}

pub fn mode(mode: &Mode) -> AgentMode {
    AgentMode {
        id: mode.id.clone(),
        label: mode.label.clone(),
        description: mode.description.clone(),
        icon: mode.icon.clone(),
        color_tier: mode.color_tier.clone(),
        is_unattended: mode.unattended,
        permission_tier: mode.permission_tier.clone().map(Value::String),
    }
}

fn usage(usage: Usage) -> AgentSnapshotPayloadLastUsage {
    // Token counts are far below the size where a float loses whole numbers.
    let count = |count: Option<u64>| count.map(|count| Number::from(count as f64));
    AgentSnapshotPayloadLastUsage {
        input_tokens: count(usage.input_tokens),
        cached_input_tokens: count(usage.cached_input_tokens),
        output_tokens: count(usage.output_tokens),
        total_cost_usd: usage.total_cost_usd.map(Number::from),
        context_window_max_tokens: count(usage.context_window_max_tokens),
        context_window_used_tokens: count(usage.context_window_used_tokens),
    }
}

fn metrics(metrics: &[Metric]) -> Vec<AgentMetric> {
    let metric = |metric: &Metric| AgentMetric {
        label: metric.label.clone(),
        value: metric.value.clone(),
        tone: (metric.tone.as_deref() == Some("ok")).then_some(AgentMetricTone::Ok),
    };
    metrics.iter().map(metric).collect()
}

/// An entry of a conversation.
pub fn entry(entry: &Entry) -> serde_json::Result<AgentTimelineEntryPayload> {
    same_form(entry)
}

/// Some of the core's types have the form that is sent. This only fails if the core and the
/// protocol disagree.
pub fn same_form<T: DeserializeOwned>(value: &impl Serialize) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::to_value(value)?)
}

/// A question of an agent or the answer to it, for a client that follows such events.
pub fn event(
    news: &Stream,
    subscription_id: Option<String>,
) -> serde_json::Result<Option<SessionOutboundMessage>> {
    let agent_id = news.agent.clone();
    Ok(match &news.news {
        News::Asked(request) => {
            let payload = AgentPermissionRequestMessagePayload {
                subscription_id,
                agent_id,
                request: same_form(request)?,
            };
            Some(SessionOutboundMessage::AgentPermissionRequest(Box::new(
                AgentPermissionRequestMessage {
                    r#type: Default::default(),
                    payload,
                },
            )))
        }
        News::Answered { request, answer } => {
            let payload = AgentPermissionResolvedMessagePayload {
                subscription_id,
                agent_id,
                request_id: request.clone(),
                resolution: same_form(answer)?,
            };
            Some(SessionOutboundMessage::AgentPermissionResolved(Box::new(
                AgentPermissionResolvedMessage {
                    r#type: Default::default(),
                    payload,
                },
            )))
        }
        _ => None,
    })
}

/// News for one subscription.
pub fn stream(
    news: &Stream,
    subscription: Option<String>,
    rewinds: bool,
) -> serde_json::Result<AgentStreamMessage> {
    let provider = news.provider.clone();
    let turn_id = news.turn.clone();
    let mut place = (None, None);
    let event = match &news.news {
        News::Started => {
            AgentStreamEventPayload::TurnStarted(Box::new(AgentStreamEventPayloadTurnStarted {
                r#type: Default::default(),
                provider,
                turn_id,
            }))
        }
        News::Saved(id) => {
            AgentStreamEventPayload::ThreadStarted(Box::new(AgentStreamEventPayloadThreadStarted {
                r#type: Default::default(),
                session_id: id.clone(),
                provider,
            }))
        }
        News::Row {
            item,
            seq,
            epoch,
            retirements,
        } => {
            let epoch = epoch_for(epoch, *retirements, rewinds);
            place = (i64::try_from(*seq).ok(), Some(epoch));
            AgentStreamEventPayload::Timeline(Box::new(AgentStreamEventPayloadTimeline {
                r#type: Default::default(),
                provider,
                item: same_form(item)?,
                turn_id,
                turn_metrics: None,
            }))
        }
        News::Asked(request) => AgentStreamEventPayload::PermissionRequested(Box::new(
            AgentStreamEventPayloadPermissionRequested {
                r#type: Default::default(),
                provider,
                request: same_form(request)?,
            },
        )),
        News::Answered { request, answer } => AgentStreamEventPayload::PermissionResolved(
            Box::new(AgentStreamEventPayloadPermissionResolved {
                r#type: Default::default(),
                provider,
                request_id: request.clone(),
                resolution: same_form(answer)?,
            }),
        ),
        News::Ended {
            outcome,
            metrics: facts,
            next_turn,
        } => match outcome {
            Outcome::Completed { usage: used, .. } => AgentStreamEventPayload::TurnCompleted(
                Box::new(AgentStreamEventPayloadTurnCompleted {
                    r#type: Default::default(),
                    provider,
                    turn_id,
                    usage: used.map(usage),
                    metrics: (!facts.is_empty()).then(|| metrics(facts)),
                    next_turn_pending: next_turn.then_some(true),
                }),
            ),
            Outcome::Failed {
                error,
                code,
                details,
            } => AgentStreamEventPayload::TurnFailed(Box::new(AgentStreamEventPayloadTurnFailed {
                r#type: Default::default(),
                provider,
                turn_id,
                error: error.clone(),
                code: code.clone(),
                diagnostic: details.clone(),
            })),
            Outcome::Canceled { reason } => AgentStreamEventPayload::TurnCanceled(Box::new(
                AgentStreamEventPayloadTurnCanceled {
                    r#type: Default::default(),
                    provider,
                    turn_id,
                    reason: reason.clone(),
                    next_turn_pending: next_turn.then_some(true),
                },
            )),
        },
    };
    Ok(AgentStreamMessage {
        r#type: Default::default(),
        payload: AgentStreamMessagePayload {
            subscription_id: subscription,
            agent_id: news.agent.clone(),
            event,
            timestamp: news.at.clone(),
            seq: place.0,
            epoch: place.1,
        },
    })
}

/// Asks the client to show the user an agent. `notifies` says whether to do more than that.
pub fn notice(
    notice: &Notice,
    subscription_id: Option<String>,
    notifies: bool,
    server: &str,
) -> AgentAttentionRequiredMessage {
    use AgentAttentionRequiredMessagePayloadNotificationDataReason as Inner;
    use AgentAttentionRequiredMessagePayloadReason as Outer;
    let (outer, inner) = match notice.reason {
        Reason::Finished => (Outer::Finished, Inner::Finished),
        Reason::Error => (Outer::Error, Inner::Error),
        Reason::Permission => (Outer::Permission, Inner::Permission),
    };
    let notification = AgentAttentionRequiredMessagePayloadNotification {
        title: notices::title(notice.reason).into(),
        body: notice.text.clone(),
        data: AgentAttentionRequiredMessagePayloadNotificationData {
            server_id: server.into(),
            workspace_id: Some(notice.workspace.clone()),
            agent_id: notice.agent.clone(),
            reason: inner,
        },
    };
    let payload = AgentAttentionRequiredMessagePayload {
        subscription_id,
        agent_id: notice.agent.clone(),
        reason: outer,
        timestamp: notice.at.clone(),
        should_notify: notifies,
        notification: Some(notification),
    };
    AgentAttentionRequiredMessage {
        r#type: Default::default(),
        payload,
    }
}

/// The same for old clients, as a part of the conversation.
pub fn old_notice(
    notice: &Notice,
    provider: &str,
    notifies: bool,
    server: &str,
) -> AgentStreamMessage {
    use AgentStreamEventPayloadAttentionRequiredNotificationDataReason as Inner;
    use AgentStreamEventPayloadAttentionRequiredReason as Outer;
    let (outer, inner) = match notice.reason {
        Reason::Finished => (Outer::Finished, Inner::Finished),
        Reason::Error => (Outer::Error, Inner::Error),
        Reason::Permission => (Outer::Permission, Inner::Permission),
    };
    let notification = AgentStreamEventPayloadAttentionRequiredNotification {
        title: notices::title(notice.reason).into(),
        body: notice.text.clone(),
        data: AgentStreamEventPayloadAttentionRequiredNotificationData {
            server_id: server.into(),
            workspace_id: Some(notice.workspace.clone()),
            agent_id: notice.agent.clone(),
            reason: inner,
        },
    };
    let event = AgentStreamEventPayloadAttentionRequired {
        r#type: Default::default(),
        provider: provider.into(),
        reason: outer,
        timestamp: notice.at.clone(),
        should_notify: notifies,
        notification: Some(notification),
    };
    AgentStreamMessage {
        r#type: Default::default(),
        payload: AgentStreamMessagePayload {
            subscription_id: None,
            agent_id: notice.agent.clone(),
            event: AgentStreamEventPayload::AttentionRequired(Box::new(event)),
            timestamp: notice.at.clone(),
            seq: None,
            epoch: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_does_not_get_what_the_daemon_notes_for_itself() {
        let saved = |value: Value| shown::<Map<_, _>>(value.as_object().unwrap());
        let all = json!({ "cwd": "/w", "claudePromptSnapshot": {}, "mcpServers": { "a": {} } });
        assert_eq!(saved(all), json!({ "cwd": "/w" }).as_object().cloned());
        assert_eq!(saved(json!({ "paseoInstructionReceipt": {} })), None);
    }
}
