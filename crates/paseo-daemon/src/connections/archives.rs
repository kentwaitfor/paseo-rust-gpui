//! Lists the workspaces that were put away.

use std::cmp::Ordering;
use std::collections::HashMap;

use paseo_core::agents::{Agent, Visibility};
use paseo_core::names::by_language;
use paseo_core::search::Search;
use paseo_core::workspaces::Workspace;
use paseo_protocol::{
    ArchivedWorkspaceHeadItemAgentsItem, ArchivedWorkspacePayload,
    SessionOutboundMessage as Answer, WorkspaceArchiveListRequest, WorkspaceArchiveListResponse,
    WorkspaceArchiveListResponsePayload,
};

use super::Daemon;
use super::outbox::Outbox;
use crate::agents::Snapshot;

/// How many agents that fit a search come with a workspace, besides the last one that was used.
const FITTING: usize = 4;

/// The one that was put away last comes first.
pub fn latest_first(one: (&str, &str), other: (&str, &str)) -> Ordering {
    let by_time = other.0.cmp(one.0);
    by_time.then_with(|| by_language(one.1, other.1))
}

fn key(workspace: &Workspace) -> (&str, &str) {
    let at = workspace.archived_at.as_deref().unwrap_or_default();
    (at, &workspace.workspace_id)
}

/// The agents of each workspace, the last used first. Archiving is no use.
pub fn by_workspace(agents: Vec<Snapshot>) -> HashMap<String, Vec<Snapshot>> {
    let mut found: HashMap<String, Vec<Snapshot>> = HashMap::new();
    for agent in agents {
        if let Some(id) = &agent.workspace_id {
            found.entry(id.clone()).or_default().push(agent);
        }
    }
    for agents in found.values_mut() {
        agents.sort_by(|a, b| used(b).cmp(used(a)));
    }
    found
}

fn used(agent: &Agent) -> &str {
    let last = agent.last_user_message_at.as_deref();
    last.unwrap_or(&agent.created_at)
}

pub async fn list(
    daemon: &Daemon,
    request: WorkspaceArchiveListRequest,
    outbox: &Outbox,
) -> Answer {
    let mut away = in_order(daemon, outbox.form.projectless).await;
    away.retain(|(workspace, _)| {
        let before = request.before.as_ref();
        let before = before.map(|one| (&*one.archived_at, &*one.workspace_id));
        let wanted = request.workspace_id.as_deref().filter(|id| !id.is_empty());
        (request.include_background == Some(true) || !workspace.background)
            && wanted.is_none_or(|id| id == workspace.workspace_id)
            && before.is_none_or(|before| latest_first(before, key(workspace)).is_lt())
    });

    let mut agents = by_workspace(daemon.agents.all(true).await);
    let search = request.query.as_deref().and_then(Search::new);
    let limit = usize::try_from(request.limit).unwrap_or(0);
    let mut workspaces = vec![];
    let mut has_more = false;
    for (workspace, project) in away {
        let mut agents = agents.remove(&workspace.workspace_id).unwrap_or_default();
        agents.retain(|one| shows(&workspace, one));
        let names = [
            workspace.name(),
            project.as_deref().unwrap_or_default(),
            workspace.branch.as_deref().unwrap_or_default(),
        ];
        let Some(fitting) = fitting(search.as_ref(), &names, &agents) else {
            continue;
        };
        if workspaces.len() == limit {
            has_more = true;
            break;
        }
        let fitting = fitting.into_iter().filter(|index| *index > 0);
        let shown = (!agents.is_empty()).then_some(0);
        let shown = shown.into_iter().chain(fitting.take(FITTING));
        let shown = shown.map(|index| describe(&agents[index])).collect();
        workspaces.push(row(workspace, project, shown));
    }
    Answer::WorkspaceArchiveListResponse(Box::new(WorkspaceArchiveListResponse {
        r#type: Default::default(),
        payload: WorkspaceArchiveListResponsePayload {
            request_id: request.request_id,
            workspaces,
            has_more,
        },
    }))
}

/// The agents that make a workspace fit a search, the best first. None are needed if its own names
/// do. `None` if it does not fit at all.
fn fitting(search: Option<&Search>, names: &[&str; 3], agents: &[Snapshot]) -> Option<Vec<usize>> {
    let Some(search) = search.filter(|search| search.about(names).is_none()) else {
        return Some(vec![]);
    };
    let [name, project, branch] = *names;
    let mut found: Vec<_> = agents
        .iter()
        .enumerate()
        .filter_map(|(index, agent)| {
            let title = agent.title.as_deref().unwrap_or_default();
            let fit = search.about(&[name, project, branch, title])?;
            Some((fit, index))
        })
        .collect();
    found.sort_unstable();
    (!found.is_empty()).then(|| found.into_iter().map(|(_, index)| index).collect())
}

/// The archived workspaces that a client can show, with the names of their projects.
pub async fn in_order(daemon: &Daemon, projectless: bool) -> Vec<(Workspace, Option<String>)> {
    let mut away = daemon.workspaces.away().await;
    away.retain(|(_, project)| project.is_some() || projectless);
    away.sort_by(|(one, _), (other, _)| latest_first(key(one), key(other)));
    away
}

/// Agents in the background only show in a workspace that is there too.
pub fn shows(workspace: &Workspace, agent: &Agent) -> bool {
    workspace.background || agent.visibility != Visibility::Background
}

pub fn row(
    workspace: Workspace,
    project_name: Option<String>,
    agents: Vec<ArchivedWorkspaceHeadItemAgentsItem>,
) -> ArchivedWorkspacePayload {
    ArchivedWorkspacePayload {
        name: workspace.name().into(),
        agents,
        archived_at: workspace.archived_at.unwrap_or_default(),
        workspace_id: workspace.workspace_id,
        project_id: workspace.project_id,
        project_name,
        branch: workspace.branch,
    }
}

pub fn describe(agent: &Agent) -> ArchivedWorkspaceHeadItemAgentsItem {
    ArchivedWorkspaceHeadItemAgentsItem {
        id: agent.id.clone(),
        title: agent.title.clone(),
        provider: agent.provider.clone(),
    }
}
