//! What a row tells of a workspace.

use paseo_client::chat::Time;
use paseo_protocol::{
    CreationSnapshotWorkspace, WorkspaceScriptHealth, WorkspaceScriptLifecycle,
    WorkspaceScriptPayload, WorkspaceScriptPayloadType,
};

use crate::activity::Activity;
use crate::change::ChangeRequest;
use crate::key::{HostId, ProjectKey, WorkspaceKey};
use crate::state::State;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub key: WorkspaceKey,
    /// `None`, with its name, if it belongs to no project.
    pub project: Option<ProjectKey>,
    pub project_name: Option<String>,
    pub name: String,
    pub branch: Option<String>,
    pub state: State,
    /// Since when it is in this state.
    pub since: Option<Time>,
    /// How much its agents wait for.
    pub waits_for: i64,
    pub heartbeats: i64,
    pub change: Option<ChangeRequest>,
    pub service: Option<Service>,
    pub is_archiving: bool,
    pub(crate) is_background: bool,
    pub(crate) created: Option<Time>,
    pub(crate) last_prompt: Option<Time>,
    /// As the daemon writes it.
    pub(crate) pinned: Option<String>,
}

/// A program of the workspace that others can reach, such as a web server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    pub is_healthy: bool,
}

impl Workspace {
    pub(crate) fn new(
        said: &CreationSnapshotWorkspace,
        host: &HostId,
        project: Option<ProjectKey>,
        activity: Option<&Activity>,
    ) -> Self {
        let time = |time: Option<&str>| time.and_then(Time::parse);
        let flat = |text: &Option<Option<String>>| text.clone().flatten();
        let git = said.git_runtime.as_ref().and_then(Option::as_ref);
        let branch = git
            .and_then(|git| git.current_branch.clone())
            .unwrap_or_else(|| flat(&said.branch));
        let request = said.github_runtime.as_ref().and_then(Option::as_ref);
        let request = request.and_then(|request| request.pull_request.as_ref()?.as_ref());
        let (state, since) = match (State::from(&said.status), activity) {
            (State::Done, Some(activity)) if activity.state != State::Done => {
                (activity.state, activity.since)
            }
            (state, _) => (state, time(flat(&said.status_entered_at).as_deref())),
        };
        Self {
            key: WorkspaceKey {
                host: host.clone(),
                id: said.id.clone(),
            },
            project,
            project_name: said.project_id.as_deref().map(|id| {
                flat(&said.project_custom_name)
                    .or_else(|| said.project_display_name.clone())
                    .unwrap_or_else(|| name_from_id(id).into())
            }),
            name: said.name.clone(),
            branch: branch
                .map(|branch| branch.trim().to_owned())
                .filter(|branch| !branch.is_empty() && branch != "HEAD"),
            state,
            since,
            waits_for: said.waiting_on.unwrap_or_default(),
            heartbeats: said.heartbeat_count.unwrap_or_default(),
            change: request.and_then(ChangeRequest::read),
            service: Service::of(said.scripts.as_deref().unwrap_or_default()),
            is_archiving: flat(&said.archiving_at).is_some(),
            is_background: said.background == Some(true),
            created: time(said.created_at.as_deref()),
            last_prompt: time(flat(&said.last_user_message_at).as_deref()),
            pinned: flat(&said.pinned_at).filter(|time| !time.is_empty()),
        }
    }
}

impl Service {
    /// There is room for one. One that has a problem goes before the others.
    fn of(scripts: &[WorkspaceScriptPayload]) -> Option<Self> {
        let mut running = scripts
            .iter()
            .filter(|script| {
                script.lifecycle == WorkspaceScriptLifecycle::Running
                    && script.r#type != Some(WorkspaceScriptPayloadType::Script)
            })
            .map(|script| Self {
                name: script.script_name.clone(),
                is_healthy: script.health != Some(WorkspaceScriptHealth::Unhealthy),
            });
        let first = running.next()?;
        if !first.is_healthy {
            return Some(first);
        }
        Some(running.find(|other| !other.is_healthy).unwrap_or(first))
    }
}

/// What a project is called that has no name.
fn name_from_id(id: &str) -> &str {
    let last = || id.split(['\\', '/']).rfind(|part| !part.is_empty());
    let name = match id.strip_prefix("remote:github.com/") {
        Some(name) => Some(name).filter(|name| !name.is_empty()),
        None => last(),
    };
    name.unwrap_or(id)
}
