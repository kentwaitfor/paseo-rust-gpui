//! Projects and workspaces.

use std::sync::Arc;

use paseo_protocol::{
    CreationSnapshotWorkspace as Workspace, FetchWorkspacesRequestMessage,
    FetchWorkspacesResponseMessage, FetchWorkspacesResponseMessagePayload,
    FetchWorkspacesResponseMessagePayloadPageInfo, OpenProjectRequest, OpenProjectResponseMessage,
    OpenProjectResponseMessagePayload, OpenProjectResponseMessagePayloadErrorCode,
    SessionInboundMessage as Request, SessionOutboundMessage,
};

use super::{Reply, failed, unless_missing};
use crate::connections::describe::Standings;
use crate::connections::order::{self, Basis, By, CursorError, Page, Rank, Sorting, Window};
use crate::connections::outbox::Outbox;
use crate::connections::{
    Daemon, agent_requests, archives, config_requests, describe, label_requests, lists,
    project_requests, recoveries, script_requests, setup_requests, workspace_requests,
};
use crate::workspaces::{Filter, LabelsError, OpenError, Query};

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    text: &str,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    let answer = match request {
        Request::OpenProjectRequest(request) => {
            let opened = open_project(daemon, *request, outbox).await;
            SessionOutboundMessage::OpenProjectResponse(Box::new(opened))
        }
        Request::WorkspaceCreateRequest(request) => {
            let created = agent_requests::create_workspace(daemon, *request, outbox).await;
            return Ok(unless_missing(text, created));
        }
        Request::FetchWorkspaceRequest(request) => {
            workspace_requests::fetch(daemon, *request, outbox).await
        }
        Request::ArchiveWorkspaceRequest(request) => {
            workspace_requests::archive(daemon, *request, outbox).await
        }
        Request::WorkspaceArchiveInspectRequest(request) => {
            workspace_requests::inspect(daemon, *request).await
        }
        Request::ReadProjectConfigRequest(request) => config_requests::read(daemon, *request).await,
        Request::WriteProjectConfigRequest(request) => {
            config_requests::write(daemon, *request).await
        }
        Request::WorkspaceSetupStatusRequest(request) => {
            setup_requests::status(daemon, *request, outbox).await
        }
        Request::WorkspaceSetupRunRequest(request) => setup_requests::run(daemon, *request).await,
        Request::WorkspaceScriptListRequest(request) => {
            script_requests::list(daemon, *request).await
        }
        Request::WorkspaceScriptStartRequest(request) => {
            script_requests::start(daemon, *request).await
        }
        Request::StartWorkspaceScriptRequest(request) => {
            script_requests::start_old(daemon, *request).await
        }
        Request::WorkspaceScriptStopRequest(request) => {
            script_requests::stop(daemon, *request).await
        }
        Request::WorkspaceScriptTunnelOpenRequest(request) => {
            script_requests::open_tunnel(daemon, *request).await
        }
        Request::WorkspaceScriptTunnelCloseRequest(request) => {
            script_requests::close_tunnel(daemon, *request).await
        }
        Request::WorkspaceArchiveListRequest(request) => {
            archives::list(daemon, *request, outbox).await
        }
        Request::WorkspaceArchiveUndoRequest(request) => recoveries::undo(daemon, *request).await,
        Request::WorkspaceRecoveryInspectRequest(request) => {
            recoveries::inspect(daemon, *request).await
        }
        Request::WorkspaceRecoveryRestoreRequest(request) => {
            recoveries::restore(daemon, *request).await
        }
        Request::ProjectAddRequest(request) => {
            project_requests::add(daemon, *request, outbox).await
        }
        Request::ProjectCreateDirectoryRequest(request) => {
            project_requests::make(daemon, *request, outbox).await
        }
        Request::ProjectGithubCloneRequest(request) => {
            project_requests::clone(daemon, *request, outbox).await
        }
        Request::WorkspaceGithubSearchRepositoriesRequest(request) => {
            project_requests::search(daemon, *request).await
        }
        Request::ProjectRenameRequest(request) => {
            project_requests::rename(daemon, *request, outbox).await
        }
        Request::ProjectIconSetRequest(request) => {
            project_requests::choose_icon(daemon, *request).await
        }
        Request::ProjectIconGetRequest(request) => {
            project_requests::icon(daemon, *request, outbox).await
        }
        Request::ProjectIconRequest(request) => {
            project_requests::icon_in(daemon, *request, outbox).await
        }
        Request::ProjectSuggestionsRequest(request) => {
            let suggested = project_requests::suggest(daemon, *request).await;
            let refused = |error: project_requests::SuggestError| {
                failed(text, "invalid_since", error.to_string()).into()
            };
            return Ok(suggested.map_or_else(refused, Reply::from));
        }
        Request::ProjectRemoveRequest(request) => {
            workspace_requests::remove_project(daemon, *request, outbox).await
        }
        Request::WorkspaceClearAttentionRequest(request) => {
            workspace_requests::seen(daemon, *request).await
        }
        Request::WorkspaceTitleSetRequest(request) => {
            workspace_requests::rename(daemon, *request, outbox).await
        }
        Request::WorkspacePinSetRequest(request) => {
            workspace_requests::pin(daemon, *request, outbox).await
        }
        Request::WorkspaceMetadataUpdateRequest(request) => {
            workspace_requests::note(daemon, *request).await
        }
        Request::WorkspaceLabelAssignmentSetRequest(request) => {
            return Ok(labeled(text, label_requests::set(daemon, *request).await));
        }
        Request::WorkspaceLabelUpdateRequest(request) => {
            return Ok(labeled(text, label_requests::edit(daemon, *request).await));
        }
        Request::WorkspaceLabelDeleteRequest(request) => {
            return Ok(labeled(
                text,
                label_requests::delete(daemon, *request).await,
            ));
        }
        Request::WorkspaceLabelDeleteInspectRequest(request) => {
            return Ok(labeled(
                text,
                label_requests::inspect(daemon, *request).await,
            ));
        }
        Request::WorkspaceMarkUnreadRequest(request) => {
            workspace_requests::unread(daemon, *request).await
        }
        other => return Err(other),
    };
    Ok(answer.into())
}

fn labeled(text: &str, answer: Result<SessionOutboundMessage, LabelsError>) -> Reply {
    match answer {
        Ok(answer) => answer.into(),
        Err(error) => failed(text, error.code(), error.to_string()).into(),
    }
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
        Ok(entry) => {
            workspaces.look(&entry.workspace.cwd, outbox.looker());
            let entry = recoveries::with_agents(daemon, entry).await;
            let scripts = daemon.scripts.of(&entry.workspace).await;
            (
                Some(describe::workspace(entry, scripts, &daemon.code_hosts)),
                None,
                None,
            )
        }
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
    let standings = &outbox.session.standings;
    standings.keep_only(&daemon.workspaces.active().await);
    let rows = ranked(daemon, &wanted, standings).await;
    let sort = request.sort.unwrap_or_default();
    let page = if sort.is_empty() {
        order::page(&basis(&wanted), rows, &window)?
    } else {
        let sorting = Sorting::new(sort.iter().map(By::from));
        sorting.page(rows.into_iter().map(|(_, row)| row).collect(), &window)?
    };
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

/// The workspaces that are wanted, each with its place in the usual order.
async fn ranked(daemon: &Daemon, wanted: &Filter, standings: &Standings) -> Vec<(Rank, Workspace)> {
    let entries = daemon.workspaces.list(wanted).await;
    let folders = entries.iter().map(|entry| entry.workspace.cwd.as_str());
    let configured = daemon.scripts.read(folders).await;
    let agents = daemon.agents.all(true).await;
    let terminals = daemon.terminals.all();
    let mut rows = vec![];
    for entry in entries {
        let Some(closeness) = wanted.closeness(&entry) else {
            continue;
        };
        let scripts = daemon.scripts.shown(&configured, &entry.workspace);
        let hosts = &daemon.code_hosts;
        let row = describe::listed(entry, scripts, &agents, &terminals, standings, hosts);
        rows.push((Rank::of_workspace(&row, closeness), row));
    }
    rows
}

fn basis(wanted: &Filter) -> Basis {
    match &wanted.query {
        // Another search may go on from here, as long as it is one.
        Some(_) => Basis::Search(String::new()),
        None => Basis::Newest,
    }
}

/// The first workspaces in the usual order, for somebody who is not connected.
pub async fn first(
    daemon: &Daemon,
    wanted: &Filter,
    limit: usize,
) -> Result<Page<Workspace>, CursorError> {
    let rows = ranked(daemon, wanted, &Standings::default()).await;
    let window = Window {
        limit,
        cursor: None,
    };
    order::page(&basis(wanted), rows, &window)
}
