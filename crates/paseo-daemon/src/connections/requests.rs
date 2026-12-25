//! Answers to requests.

use std::collections::HashMap;
use std::sync::Arc;

use paseo_protocol::{
    DaemonFrame, DecodeError, FetchWorkspacesRequestMessage, FetchWorkspacesResponseMessage,
    FetchWorkspacesResponseMessagePayload, FetchWorkspacesResponseMessagePayloadPageInfo,
    OpenProjectRequest, OpenProjectResponseMessage, OpenProjectResponseMessagePayload,
    OpenProjectResponseMessagePayloadErrorCode, RpcErrorMessage, RpcErrorMessagePayload,
    SessionEventsSetSubscriptionResponse, SessionEventsSetSubscriptionResponsePayload,
    SessionInboundMessage as Request, SessionOutboundMessage,
};
use serde_json::{Map, Value};

use super::agent_requests::ListError;
use super::lists::{self, List};
use super::order::{self, Basis, By, CursorError, Rank, Sorting};
use super::outbox::Outbox;
use super::server_info::{self, PASEO_VERSION, session, status};
use super::{
    Daemon, agent_requests, change_requests, describe, diagnostics, file_requests, import_requests,
    keeping_requests, password_requests, provider_requests, queue_requests, settings,
    subagent_requests, subscription_id, voice, workspace_requests,
};
use crate::agents::AgentError;
use crate::lifecycle::Notice;
use crate::workspaces::{Filter, OpenError, Query};

/// Answers one request into `outbox`. `text` is the request as it came, for the answer to one
/// that the daemon cannot do.
pub async fn answer(daemon: &Arc<Daemon>, request: Request, text: &str, outbox: &Outbox) {
    let answered = match request {
        Request::OpenProjectRequest(request) => Ok(SessionOutboundMessage::OpenProjectResponse(
            Box::new(open_project(daemon, *request, outbox).await),
        )),
        Request::AgentCreateRequest(request) => {
            agent_requests::create(daemon, *request, outbox).await
        }
        Request::CreateAgentRequest(request) => {
            match agent_requests::create_as_before(daemon, *request, outbox).await {
                Ok(()) => return,
                Err(missing) => Err(missing),
            }
        }
        Request::WorkspaceCreateRequest(request) => {
            agent_requests::create_workspace(daemon, *request, outbox).await
        }
        Request::ListProviderModelsRequest(request) => {
            Ok(provider_requests::models(daemon, *request).await)
        }
        Request::ListProviderModesRequest(request) => {
            Ok(provider_requests::modes(daemon, *request).await)
        }
        Request::ListCommandsRequest(request) => {
            Ok(provider_requests::commands(daemon, *request).await)
        }
        Request::GetDaemonConfigRequest(request) => {
            let answer = settings::get(daemon, *request).map(session);
            let frame = answer.unwrap_or_else(|error| not_done(text, &error));
            return outbox.frame(frame).await;
        }
        Request::SetDaemonConfigRequest(request) => {
            let answer = settings::change(daemon, *request).await.map(session);
            let frame = answer.unwrap_or_else(|error| not_done(text, &error));
            return outbox.frame(frame).await;
        }
        Request::DaemonAuthPasswordSetRequest(request) => {
            let changed = password_requests::change(daemon, *request, outbox).await;
            let frame = changed.map(session);
            let frame = frame.unwrap_or_else(|e| failed(text, e.code(), e.to_string()));
            return outbox.frame(frame).await;
        }
        Request::UsageListReportsRequest(request) => Ok(settings::usage(*request)),
        Request::ProviderUsageListRequest(_) => {
            let failed = failed(
                text,
                "provider_usage_list_failed",
                settings::NO_USAGE.into(),
            );
            return outbox.frame(failed).await;
        }
        Request::FetchRecentProviderSessionsRequest(request) => {
            match import_requests::earlier(daemon, *request).await {
                Ok(answer) => Ok(answer),
                Err(error) => {
                    return outbox.frame(failed(text, "invalid_since", error)).await;
                }
            }
        }
        Request::ResumeAgentRequest(request) => {
            let resumed = import_requests::resume(daemon, *request, outbox).await;
            let frame = resumed.unwrap_or_else(|e| failed(text, "agent_resume_failed", e));
            return outbox.frame(frame).await;
        }
        Request::ImportAgentRequest(request) => {
            return import_requests::import(daemon, *request, outbox).await;
        }
        Request::ArchiveAgentRequest(request) => {
            match keeping_requests::archive(daemon, *request).await {
                Ok(answer) => Ok(answer),
                Err(error) => return outbox.frame(broken(text, &error)).await,
            }
        }
        Request::DeleteAgentRequest(request) => {
            match keeping_requests::delete(daemon, *request).await {
                Ok(answer) => Ok(answer),
                Err(error) => return outbox.frame(broken(text, &error)).await,
            }
        }
        Request::RefreshAgentRequest(request) => {
            let refreshed = keeping_requests::refresh(daemon, *request, outbox).await;
            let frame = refreshed.unwrap_or_else(|e| failed(text, "agent_refresh_failed", e));
            return outbox.frame(frame).await;
        }
        Request::AgentUnarchiveRequest(request) => {
            Ok(keeping_requests::unarchive(daemon, *request).await)
        }
        Request::CloseItemsRequest(request) => {
            Ok(keeping_requests::close_all(daemon, *request).await)
        }
        Request::UpdateAgentRequest(request) => {
            Ok(keeping_requests::update(daemon, *request, outbox).await)
        }
        Request::AgentDetachRequest(request) => {
            Ok(keeping_requests::detach(daemon, *request).await)
        }
        Request::FetchWorkspaceRequest(request) => {
            Ok(workspace_requests::fetch(daemon, *request).await)
        }
        Request::ArchiveWorkspaceRequest(request) => {
            Ok(workspace_requests::archive(daemon, *request, outbox).await)
        }
        Request::WorkspaceArchiveInspectRequest(request) => {
            Ok(workspace_requests::inspect(daemon, *request).await)
        }
        Request::ProjectRemoveRequest(request) => {
            Ok(workspace_requests::remove_project(daemon, *request, outbox).await)
        }
        Request::WorkspaceClearAttentionRequest(request) => {
            Ok(workspace_requests::seen(daemon, *request).await)
        }
        Request::DiagnosticsRequest(request) => {
            Ok(diagnostics::answer(daemon, *request, outbox).await)
        }
        Request::WorkspaceTitleSetRequest(request) => {
            Ok(workspace_requests::rename(daemon, *request, outbox).await)
        }
        Request::WorkspaceMarkUnreadRequest(request) => {
            Ok(workspace_requests::unread(daemon, *request).await)
        }
        Request::SetAgentModeRequest(request) => {
            Ok(change_requests::mode(daemon, *request, outbox).await)
        }
        Request::SetAgentModelRequest(request) => {
            Ok(change_requests::model(daemon, *request, outbox).await)
        }
        Request::SetAgentThinkingRequest(request) => {
            Ok(change_requests::thinking(daemon, *request, outbox).await)
        }
        Request::SetAgentFeatureRequest(request) => {
            Ok(change_requests::feature(daemon, *request, outbox).await)
        }
        Request::AgentConfigApplyRequest(request) => {
            Ok(change_requests::all(daemon, *request, outbox).await)
        }
        Request::GetProvidersSnapshotRequest(request) => {
            Ok(provider_requests::list(daemon, *request, outbox.form))
        }
        Request::RefreshProvidersSnapshotRequest(request) => {
            Ok(provider_requests::refresh(daemon, *request).await)
        }
        Request::ProviderInstallationInspectRequest(request) => {
            Ok(provider_requests::inspect(daemon, *request).await)
        }
        Request::ProviderDiagnosticRequest(request) => {
            Ok(provider_requests::report(daemon, *request).await)
        }
        Request::AgentTimelineListPromptsRequest(request) => {
            Ok(agent_requests::prompts(daemon, *request, outbox.form.rewinds).await)
        }
        Request::AgentForkContextRequest(request) => {
            Ok(agent_requests::copy_history(daemon, *request, outbox.form.rewinds).await)
        }
        Request::AgentTimelineSearchRequest(request) => {
            Ok(agent_requests::search(daemon, *request, outbox.form.rewinds).await)
        }
        Request::AgentBackgroundWorkListRequest(request) => {
            Ok(agent_requests::background_work(daemon, *request).await)
        }
        Request::AgentBackgroundWorkStopRequest(request) => {
            Ok(agent_requests::stop_work(daemon, *request).await)
        }
        Request::AgentProviderSubagentsListRequest(request) => {
            Ok(subagent_requests::list(daemon, *request).await)
        }
        Request::AgentProviderSubagentsArchiveRequest(request) => {
            Ok(subagent_requests::archive(daemon, *request).await)
        }
        Request::AgentProviderSubagentsTimelineGetRequest(request) => {
            Ok(subagent_requests::timeline(daemon, *request, outbox.form.subagents).await)
        }
        Request::ClearAgentAttention(request) => {
            match agent_requests::seen(daemon, *request).await {
                Some(answer) => Ok(answer),
                None => return,
            }
        }
        Request::ClientHeartbeat(presence) => return outbox.see(*presence),
        Request::SendAgentMessageRequest(request) => {
            agent_requests::send(daemon, *request, outbox.form.steers).await
        }
        Request::AgentProviderSwitchRequest(request) => {
            Ok(agent_requests::switch(daemon, *request).await)
        }
        Request::AgentQueueWithdrawRequest(request) => {
            Ok(queue_requests::withdraw(daemon, *request).await)
        }
        Request::AgentQueuePromoteRequest(request) => {
            Ok(queue_requests::promote(daemon, *request).await)
        }
        Request::AgentRewindRequest(request) => {
            Ok(agent_requests::rewind(daemon, *request, outbox.id).await)
        }
        Request::CancelAgentRequest(request) => {
            match agent_requests::cancel(daemon, *request).await {
                Some(answer) => Ok(answer),
                None => return,
            }
        }
        Request::AgentPermissionResponse(request) => {
            match agent_requests::answer(daemon, *request).await {
                // Old clients get this once, as news.
                Ok(_) if outbox.form.old.is_some() => return,
                Ok(answer) => Ok(answer),
                Err(error) => {
                    return outbox.frame(failed(text, "handler_error", error)).await;
                }
            }
        }
        Request::WaitForFinishRequest(request) => {
            Ok(agent_requests::finish(daemon, *request).await)
        }
        Request::FetchAgentRequest(request) => Ok(agent_requests::fetch(daemon, *request).await),
        Request::FetchAgentHistoryRequest(request) => {
            match agent_requests::history(daemon, *request, outbox.form).await {
                Ok(answer) => Ok(SessionOutboundMessage::FetchAgentHistoryResponse(Box::new(
                    answer,
                ))),
                Err(error) => return outbox.frame(refused(text, error)).await,
            }
        }
        Request::FetchAgentTimelineRequest(request) => {
            agent_requests::timeline(daemon, *request, outbox.form.rewinds).await
        }
        Request::FileExplorerRequest(request) => {
            match file_requests::explore(daemon, *request, outbox).await {
                Some(answer) => Ok(answer),
                None => return,
            }
        }
        Request::FsFileSubscribeRequest(request) => {
            let named = request.subscription_id.as_deref();
            if let Err(refusal) = subscription_id::allow(outbox.form, named) {
                return outbox.frame(not_done(text, &refusal.to_string())).await;
            }
            return file_requests::follow(daemon, *request, outbox).await;
        }
        Request::FsFileUnsubscribeRequest(request) => {
            outbox.release(&request.subscription_id);
            Ok(file_requests::unfollowed(*request))
        }
        Request::DirectorySuggestionsRequest(request) => {
            Ok(file_requests::suggest(daemon, *request, outbox).await)
        }
        Request::SetVoiceMode(request) => match voice::switch(*request) {
            Some(answer) => Ok(answer),
            None => return,
        },
        Request::Ping(request) => Ok(server_info::pong(*request)),
        Request::DaemonGetStatusRequest(request) => {
            let providers = request.include_providers != Some(false);
            let details = server_info::details(daemon, request.request_id, providers);
            Ok(SessionOutboundMessage::DaemonGetStatusResponse(Box::new(
                details,
            )))
        }
        Request::RestartServerRequest(request) => {
            let reason = request.reason.filter(|reason| !reason.trim().is_empty());
            let reason = reason.map(|reason| ("reason", reason));
            outbox
                .frame(noted(
                    "restart_requested",
                    request.request_id,
                    reason,
                    outbox,
                ))
                .await;
            return Notice::Restart.send();
        }
        Request::ShutdownServerRequest(request) => {
            outbox
                .frame(noted(
                    "shutdown_requested",
                    request.request_id,
                    None,
                    outbox,
                ))
                .await;
            return Notice::Stop.send();
        }
        _ => return outbox.frame(unknown(text)).await,
    };
    match answered {
        Ok(answer) => outbox.send(answer).await,
        Err(missing) => {
            let error = format!("This daemon cannot {missing} yet");
            outbox.frame(failed(text, "unsupported", error)).await;
        }
    }
}

/// Tells the client that its request about the daemon itself was heard.
fn noted(
    what: &str,
    request_id: String,
    reason: Option<(&str, String)>,
    outbox: &Outbox,
) -> DaemonFrame {
    let client = ("clientId", outbox.session.client.clone());
    let fields = [Some(client), reason, Some(("requestId", request_id))];
    let fields = fields.into_iter().flatten();
    status(
        what,
        fields
            .map(|(name, value)| (name.into(), value.into()))
            .collect(),
    )
}

/// Answers a list, or says why not.
pub async fn list(daemon: &Daemon, list: List, text: &str, outbox: &Outbox) -> DaemonFrame {
    // Paseo says more only if the client chose the order.
    let sorted = matches!(&list, List::Agents(request)
        if request.sort.as_ref().is_some_and(|sort| !sort.is_empty()));
    if let Err(refusal) = subscription_id::allow(outbox.form, list.named()) {
        return not_done(text, &refusal.to_string());
    }
    match lists::answer(daemon, list, outbox).await {
        Ok(answer) => session(answer),
        Err(ListError::Cursor(error)) if sorted => {
            let error = format!("Failed to fetch agents: {error}");
            failed(text, "invalid_cursor", error)
        }
        Err(error) => refused(text, error),
    }
}

fn refused(text: &str, error: ListError) -> DaemonFrame {
    let code = match error {
        ListError::Missing(_) => "unsupported",
        ListError::Invalid(_) => "invalid_request",
        ListError::Cursor(_) => "invalid_cursor",
    };
    failed(text, code, error.to_string())
}

/// Changes what the client hears about. This happens before the next message is read, so a client
/// may ask to follow an agent and give it work without waiting in between.
///
/// Returns the request if it still has to be answered.
pub async fn subscribe(request: Request, text: &str, outbox: &Outbox) -> Option<Request> {
    let list = match request {
        Request::FetchAgentsRequest(request) => List::Agents(request),
        Request::FetchWorkspacesRequest(request) => List::Workspaces(request),
        Request::ProjectListRequest(request) => List::Projects(request),
        Request::AgentQueueSyncRequest(request) => List::Queue(request),
        Request::AgentTimelineSetSubscriptionRequest(request) => List::Timelines(request),
        Request::SessionEventsSetSubscriptionRequest(request) => {
            let id = uuid::Uuid::new_v4().to_string();
            let notifies = request.notifications == Some(true);
            outbox.follow_events(id.clone(), request.events, notifies);
            let answer = SessionEventsSetSubscriptionResponse {
                r#type: Default::default(),
                payload: SessionEventsSetSubscriptionResponsePayload {
                    request_id: request.request_id,
                    subscription_id: Some(id),
                },
            };
            outbox
                .send(
                    SessionOutboundMessage::SessionEventsSetSubscriptionResponse(Box::new(answer)),
                )
                .await;
            return None;
        }
        Request::CreationSubscribeRequest(request) => List::Creation(request),
        Request::DaemonClientsListRequest(request) => List::Clients(request),
        Request::SubscriptionReleaseRequest(request) => List::Release(request),
        request => return Some(request),
    };
    outbox.list(list, text.to_owned()).await;
    None
}

async fn open_project(
    daemon: &Daemon,
    request: OpenProjectRequest,
    outbox: &Outbox,
) -> OpenProjectResponseMessage {
    let workspaces = &daemon.workspaces;
    let opened = match !outbox.form.projectless && workspaces.is_managed_there(&request.cwd) {
        true => Err(OpenError::NeedsNewer),
        false => workspaces.open(&request.cwd).await,
    };
    let (workspace, error, error_code) = match opened {
        Ok(entry) => (Some(describe::workspace(entry)), None, None),
        Err(error) => {
            let code = matches!(error, OpenError::NotFound(_)).then_some(Some(
                OpenProjectResponseMessagePayloadErrorCode::DirectoryNotFound,
            ));
            (None, Some(error.to_string()), code)
        }
    };
    OpenProjectResponseMessage {
        r#type: Default::default(),
        payload: OpenProjectResponseMessagePayload {
            request_id: request.request_id,
            workspace,
            error,
            error_code,
        },
    }
}

pub fn wanted(daemon: &Daemon, request: &FetchWorkspacesRequestMessage, outbox: &Outbox) -> Filter {
    let filter = request.filter.as_ref();
    let named = |text: Option<&String>| {
        let text = text.map(|text| text.trim().to_owned());
        text.filter(|text| !text.is_empty())
    };
    let background = request
        .include_background
        .or(filter.and_then(|filter| filter.include_background));
    Filter {
        project: named(filter.and_then(|filter| filter.project_id.as_ref())),
        within: named(filter.and_then(|filter| filter.cwd.as_ref()))
            .map(|folder| daemon.workspaces.absolute(&folder)),
        query: filter.and_then(|filter| Query::new(filter.query.as_deref()?)),
        prefix: filter
            .and_then(|filter| filter.id_prefix.clone())
            .unwrap_or_default(),
        background: background == Some(true),
        needs_project: !outbox.form.projectless,
    }
}

pub async fn fetch_workspaces(
    daemon: &Daemon,
    request: FetchWorkspacesRequestMessage,
    subscription: Option<String>,
    outbox: &Outbox,
) -> Result<FetchWorkspacesResponseMessage, CursorError> {
    let wanted = wanted(daemon, &request, outbox);
    let window = agent_requests::window(request.page.map(|page| (page.limit, page.cursor)));
    let agents = daemon.agents.all(true).await;
    let mut places = HashMap::new();
    let mut rows = vec![];
    for entry in daemon.workspaces.list(&wanted).await {
        let Some(closeness) = wanted.closeness(&entry) else {
            continue;
        };
        let id = entry.workspace.workspace_id.clone();
        places.insert(id, entry.workspace.clone());
        let row = describe::listed(entry, &agents);
        rows.push((Rank::of_workspace(&row, closeness), row));
    }
    let sort = request.sort.unwrap_or_default();
    let page = if sort.is_empty() {
        let reading = match &wanted.query {
            // Another search may go on from here, as long as it is one.
            Some(_) => Basis::Search(String::new()),
            None => Basis::Newest,
        };
        order::page(&reading, rows, &window)?
    } else {
        let sorting = Sorting::new(sort.iter().map(By::from));
        sorting.page(rows.into_iter().map(|(_, row)| row).collect(), &window)?
    };
    let shown = page.rows.iter();
    let shown = shown.filter_map(|row| places.remove(&row.id));
    daemon.workspaces.look_at(shown.collect());
    let empty = match window.cursor {
        None => daemon.workspaces.empty_projects(&wanted).await,
        Some(_) => vec![],
    };
    Ok(FetchWorkspacesResponseMessage {
        r#type: Default::default(),
        payload: FetchWorkspacesResponseMessagePayload {
            request_id: request.request_id,
            subscription_id: subscription.map(Some),
            page_info: FetchWorkspacesResponseMessagePayloadPageInfo {
                next_cursor: page.next,
                prev_cursor: window.cursor,
                has_more: page.has_more,
                total_count: i64::try_from(page.total).ok(),
            },
            entries: page.rows,
            empty_projects: Some(empty.iter().map(lists::project).collect()),
            sync: None,
        },
    })
}

/// The answer to a message that breaks the protocol, or comes from a newer client.
pub fn refuse(text: &str, error: &DecodeError) -> DaemonFrame {
    if request_of(text).is_some() {
        return unknown(text);
    }
    let error = format!("Invalid message: {error}");
    status(
        "error",
        Map::from_iter([("message".to_owned(), Value::String(error))]),
    )
}

fn unknown(text: &str) -> DaemonFrame {
    let error = format!("Unknown request, try upgrading the daemon (currently v{PASEO_VERSION})");
    failed(text, "unknown_schema", error)
}

/// The answer to a request that went wrong, if it has no other way to say so.
fn broken(text: &str, error: &AgentError) -> DaemonFrame {
    not_done(text, &error.to_string())
}

fn not_done(text: &str, error: &str) -> DaemonFrame {
    failed(text, "handler_error", format!("Request failed: {error}"))
}

fn failed(text: &str, code: &str, error: String) -> DaemonFrame {
    let (request_id, request_type) = request_of(text).unwrap_or_default();
    rpc_error(request_id, request_type, code, error)
}

fn rpc_error(
    request_id: String,
    request_type: Option<String>,
    code: &str,
    error: String,
) -> DaemonFrame {
    session(SessionOutboundMessage::RpcError(Box::new(
        RpcErrorMessage {
            r#type: Default::default(),
            payload: RpcErrorMessagePayload {
                request_id,
                request_type,
                error,
                code: Some(code.into()),
            },
        },
    )))
}

/// The answer to a request that the client has no right to make. `None` for messages that have no
/// answer.
pub fn denied(request: &Request) -> Option<DaemonFrame> {
    let request = serde_json::to_value(request).ok()?;
    let request_id = request.get("requestId")?.as_str()?;
    let kind = request.get("type")?.as_str()?;
    let code = match kind.starts_with("hosts.") {
        true => "permission_denied",
        false => "access_denied",
    };
    let error = format!("Session is not authorized for {kind}");
    Some(rpc_error(request_id.into(), Some(kind.into()), code, error))
}

/// The id and type of a request, even if the rest of it cannot be read.
fn request_of(text: &str) -> Option<(String, Option<String>)> {
    let frame: Value = serde_json::from_str(text).ok()?;
    let message = frame
        .get("message")
        .filter(|_| frame["type"] == "session")?;
    let kind = message
        .get("type")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some((message.get("requestId")?.as_str()?.to_owned(), kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use paseo_protocol::{ClientFrame, decode, encode};

    fn json(reply: &DaemonFrame) -> Value {
        serde_json::from_str(&encode(reply).unwrap()).unwrap()
    }

    #[test]
    fn a_request_the_daemon_does_not_know_gets_an_error_with_its_id() {
        let error = decode::<ClientFrame>("odd").unwrap_err();
        let request = r#"{"type":"session","message":{"type":"new.thing","requestId":"r1"}}"#;
        let reply = json(&refuse(request, &error));
        assert_eq!(reply["message"]["type"], "rpc_error");
        assert_eq!(reply["message"]["payload"]["requestId"], "r1");
        assert_eq!(reply["message"]["payload"]["requestType"], "new.thing");
        assert_eq!(reply["message"]["payload"]["code"], "unknown_schema");
        let reply = json(&failed(request, "unsupported", "not yet".into()));
        assert_eq!(reply["message"]["payload"]["error"], "not yet");
        let reply = json(&refuse(r#"{"type":"nonsense"}"#, &error));
        assert_eq!(reply["message"]["payload"]["status"], "error");
    }
}
