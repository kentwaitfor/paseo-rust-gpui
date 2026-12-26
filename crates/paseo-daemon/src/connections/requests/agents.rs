//! Agents and their conversations.

use std::sync::Arc;

use paseo_protocol::{SessionInboundMessage as Request, SessionOutboundMessage};

use super::{Reply, broken, failed, not_done, refused};
use crate::connections::outbox::Outbox;
use crate::connections::{
    Daemon, agent_requests, change_requests, import_requests, keeping_requests, queue_requests,
    subagent_requests, timeline_requests,
};

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    text: &str,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    Ok(match request {
        Request::AgentCreateRequest(request) => agent_requests::create(daemon, *request, outbox)
            .await
            .into(),
        Request::CreateAgentRequest(request) => {
            agent_requests::create_as_before(daemon, *request, outbox).await;
            Reply::Nothing
        }
        Request::FetchRecentProviderSessionsRequest(request) => {
            let earlier = import_requests::earlier(daemon, *request).await;
            earlier.map_or_else(|e| failed(text, "invalid_since", e).into(), Reply::from)
        }
        Request::ResumeAgentRequest(request) => {
            let resumed = import_requests::resume(daemon, *request, outbox).await;
            let frame = resumed.unwrap_or_else(|e| failed(text, "agent_resume_failed", e));
            frame.into()
        }
        Request::ImportAgentRequest(request) => {
            import_requests::import(daemon, *request, outbox).await;
            Reply::Nothing
        }
        Request::ArchiveAgentRequest(request) => {
            let archived = keeping_requests::archive(daemon, *request, outbox).await;
            archived.map_or_else(|e| broken(text, &e).into(), Reply::from)
        }
        Request::DeleteAgentRequest(request) => {
            let deleted = keeping_requests::delete(daemon, *request).await;
            deleted.map_or_else(|e| broken(text, &e).into(), Reply::from)
        }
        Request::RefreshAgentRequest(request) => {
            let refreshed = keeping_requests::refresh(daemon, *request, outbox).await;
            let frame = refreshed.unwrap_or_else(|e| failed(text, "agent_refresh_failed", e));
            frame.into()
        }
        Request::AgentTimelineAppendRequest(_) => not_done(
            text,
            "Only plugin sessions can append plugin timeline items",
        )
        .into(),
        Request::AgentUnarchiveRequest(request) => {
            keeping_requests::unarchive(daemon, *request).await.into()
        }
        Request::CloseItemsRequest(request) => {
            keeping_requests::close_all(daemon, *request, outbox)
                .await
                .into()
        }
        Request::UpdateAgentRequest(request) => {
            let updated = keeping_requests::update(daemon, *request, outbox).await;
            updated.into()
        }
        Request::AgentMetadataUpdateRequest(request) => {
            keeping_requests::note(daemon, *request).await.into()
        }
        Request::AgentDetachRequest(request) => keeping_requests::detach(daemon, *request, outbox)
            .await
            .into(),
        Request::SetAgentModeRequest(request) => {
            change_requests::mode(daemon, *request, outbox).await.into()
        }
        Request::SetAgentModelRequest(request) => {
            let set = change_requests::model(daemon, *request, outbox).await;
            set.into()
        }
        Request::SetAgentThinkingRequest(request) => {
            let set = change_requests::thinking(daemon, *request, outbox).await;
            set.into()
        }
        Request::SetAgentFeatureRequest(request) => {
            let set = change_requests::feature(daemon, *request, outbox).await;
            set.into()
        }
        Request::AgentConfigApplyRequest(request) => {
            change_requests::all(daemon, *request, outbox).await.into()
        }
        Request::AgentTimelineListPromptsRequest(request) => {
            let prompts = agent_requests::prompts(daemon, *request, outbox.form.rewinds).await;
            prompts.into()
        }
        Request::AgentForkContextRequest(request) => {
            let copied = agent_requests::copy_history(daemon, *request, outbox.form.rewinds).await;
            copied.into()
        }
        Request::AgentTimelineSearchRequest(request) => {
            let found = agent_requests::search(daemon, *request, outbox.form.rewinds).await;
            found.into()
        }
        Request::AgentBackgroundWorkListRequest(request) => {
            let going = agent_requests::background_work(daemon, *request).await;
            going.into()
        }
        Request::AgentBackgroundWorkStopRequest(request) => {
            agent_requests::stop_work(daemon, *request, outbox)
                .await
                .into()
        }
        Request::AgentProviderSubagentsListRequest(request) => {
            subagent_requests::list(daemon, *request).await.into()
        }
        Request::AgentProviderSubagentsArchiveRequest(request) => {
            subagent_requests::archive(daemon, *request).await.into()
        }
        Request::AgentProviderSubagentsTimelineGetRequest(request) => {
            let said = subagent_requests::timeline(daemon, *request, outbox.form.subagents).await;
            said.into()
        }
        Request::ClearAgentAttention(request) => {
            agent_requests::seen(daemon, *request).await.into()
        }
        Request::SendAgentMessageRequest(request) => {
            agent_requests::send(daemon, *request, outbox.form.steers)
                .await
                .into()
        }
        Request::AgentProviderSwitchRequest(request) => {
            agent_requests::switch(daemon, *request).await.into()
        }
        Request::AgentQueueWithdrawRequest(request) => {
            queue_requests::withdraw(daemon, *request).await.into()
        }
        Request::AgentQueuePromoteRequest(request) => {
            queue_requests::promote(daemon, *request).await.into()
        }
        Request::AgentRewindRequest(request) => {
            let rewound = agent_requests::rewind(daemon, *request, outbox.id).await;
            rewound.into()
        }
        Request::CancelAgentRequest(request) => {
            agent_requests::cancel(daemon, *request).await.into()
        }
        Request::AgentPermissionResponse(request) => {
            match agent_requests::answer(daemon, *request).await {
                // Old clients get this once, as news.
                Ok(_) if outbox.form.old.is_some() => Reply::Nothing,
                Ok(answer) => answer.into(),
                Err(error) => {
                    let what = format!("Failed to respond to permission: {error}");
                    outbox.log(&what).await;
                    not_done(text, &error).into()
                }
            }
        }
        Request::WaitForFinishRequest(request) => {
            agent_requests::finish(daemon, *request).await.into()
        }
        Request::FetchAgentRequest(request) => agent_requests::fetch(daemon, *request).await.into(),
        Request::FetchAgentHistoryRequest(request) => {
            match agent_requests::history(daemon, *request, outbox.form).await {
                Ok(answer) => {
                    SessionOutboundMessage::FetchAgentHistoryResponse(Box::new(answer)).into()
                }
                Err(error) => refused(text, error).into(),
            }
        }
        Request::FetchAgentTimelineRequest(request) => {
            timeline_requests::answer(daemon, *request, outbox).await;
            Reply::Nothing
        }
        other => return Err(other),
    })
}
