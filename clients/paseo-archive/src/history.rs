//! Hosts that cannot list what they archived tell all agents that they ever had.

use std::rc::Rc;

use crate::workspaces::latest_first;
use crate::{Agent, Known, Place, Workspace};

/// An agent in the history of a host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastAgent {
    pub id: String,
    pub title: Option<String>,
    pub provider: String,
    pub workspace: Option<String>,
    pub workspace_name: Option<String>,
    pub project: Option<String>,
    pub project_id: Option<String>,
    pub branch: Option<String>,
    /// Where it worked.
    pub folder: String,
    /// In milliseconds since 1970.
    pub last_active_at: i64,
    pub archived_at: Option<i64>,
}

/// The archived workspaces that these agents were in. If no agent of a workspace is archived, the
/// user never put it away.
pub fn workspaces<H: Clone + Ord>(
    host: &H,
    mut agents: Vec<PastAgent>,
    known: &impl Known<H>,
) -> Vec<Rc<Workspace<H>>> {
    agents.sort_by_key(|agent| std::cmp::Reverse(agent.last_active_at));
    let mut found: Vec<(Workspace<H>, Option<i64>)> = vec![];
    for agent in agents {
        let Some(workspace) = agent.workspace.filter(|id| !id.is_empty()) else {
            continue;
        };
        let place = Place {
            host: host.clone(),
            workspace,
        };
        if known.has_workspace(&place) {
            continue;
        }
        let one = Rc::new(Agent {
            id: agent.id,
            title: agent.title,
            provider: agent.provider,
        });
        if let Some((workspace, archived_at)) =
            found.iter_mut().find(|(other, _)| other.place == place)
        {
            workspace.agents.push(one);
            *archived_at = (*archived_at).max(agent.archived_at);
            continue;
        }
        let name = agent.workspace_name.filter(|name| !name.is_empty());
        // The latest agent saw the latest name and branch.
        let workspace = Workspace {
            place,
            name: name.unwrap_or_else(|| last_part(&agent.folder).to_owned()),
            project: agent.project,
            project_id: agent.project_id,
            branch: agent.branch,
            archived_at: 0,
            agents: vec![one],
        };
        found.push((workspace, agent.archived_at));
    }
    let archived = found.into_iter().filter_map(|(workspace, archived_at)| {
        Some(Workspace {
            archived_at: archived_at?,
            ..workspace
        })
    });
    let mut archived: Vec<_> = archived.map(Rc::new).collect();
    archived.sort_by(|a, b| latest_first(a, b));
    archived
}

fn last_part(folder: &str) -> &str {
    let mut parts = folder.rsplit(['/', '\\']);
    parts.find(|part| !part.is_empty()).unwrap_or(folder)
}
