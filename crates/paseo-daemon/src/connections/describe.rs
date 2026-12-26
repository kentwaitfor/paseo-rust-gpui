//! Workspaces in the form that clients read.

use paseo_core::agents::{Standing, Visibility};
use paseo_core::git::Upstream;
use paseo_core::pull_requests::Trait;
use paseo_core::scripts::Shown as Script;
use paseo_core::workspaces::setup::Stage;
use paseo_core::workspaces::{Project, ProjectKind, Workspace, WorkspaceKind};
use paseo_protocol::{
    CreationSnapshotWorkspace, CreationSnapshotWorkspaceDiffStat,
    CreationSnapshotWorkspaceGitRuntime, CreationSnapshotWorkspaceGitRuntimeAheadBehind,
    CreationSnapshotWorkspaceProjectKind, CreationSnapshotWorkspaceSetupStatus,
    CreationSnapshotWorkspaceStatus, CreationSnapshotWorkspaceWorkspaceKind, ForgeWeb, Number,
    ProjectCheckoutLitePayload, ProjectCheckoutLitePayloadOption,
    ProjectCheckoutLitePayloadOption2, ProjectCheckoutLitePayloadOption3, ProjectPlacementPayload,
};

use crate::adapters::git;
use crate::agents::Snapshot;
use crate::code_hosts::{CodeHosts, Web};
use crate::terminals::Shown;
use crate::workspaces::{Entry, folder_name};

mod hosted;
mod scripts;
mod standings;

pub use scripts::scripts;
pub use standings::Standings;

/// A workspace on its own, as in the answer to opening one.
pub fn workspace(entry: Entry, own: Vec<Script>, hosts: &CodeHosts) -> CreationSnapshotWorkspace {
    let hosted = entry.git.as_ref();
    let hosted = hosted.map(|git| hosts.shown(&entry.workspace.cwd, git));
    let mut described = alone(entry, own);
    if let Some((said, web)) = hosted {
        described.forge.clone_from(&said.host);
        described.github_runtime = Some(Some(hosted::runtime(said)));
        described.forge_web = web.map(forge_web);
    }
    described
}

pub fn forge_web(web: Web) -> ForgeWeb {
    ForgeWeb {
        host: web.host,
        reference_repository: web.origin.as_ref().map(ToString::to_string),
    }
}

/// `None` if there is nothing to tell, as Paseo does it.
pub fn traits(traits: &[Trait]) -> Option<Vec<String>> {
    let word = |one: &Trait| match one {
        Trait::Manual => "manual",
        Trait::ActionRequired => "action_required",
        Trait::Warning => "warning",
    };
    let words = traits.iter().map(|one| word(one).to_owned()).collect();
    Some(words).filter(|words: &Vec<_>| !words.is_empty())
}

/// Without what a code host says.
fn alone(entry: Entry, own: Vec<Script>) -> CreationSnapshotWorkspace {
    let Entry {
        workspace,
        project,
        git,
        lines,
        setup,
        archiving_at,
        ..
    } = entry;
    let name = match (
        &workspace.title,
        git.as_ref().and_then(|git| git.branch.as_ref()),
    ) {
        (None, Some(branch)) => branch.clone(),
        _ => workspace.name().to_owned(),
    };
    let branch = git
        .as_ref()
        .and_then(|git| git.branch.clone())
        .or(workspace.branch.clone());
    let placement = project.as_ref().map(|project| place(&workspace, project));
    let project = project.as_ref();
    let root = workspace.worktree_root.as_deref();
    let root = root.filter(|_| workspace.is_paseo_owned_worktree);
    let worktree_slug = root.and_then(folder_name);
    CreationSnapshotWorkspace {
        parent_workspace_id: workspace.parent_workspace_id,
        id: workspace.workspace_id,
        project_id: workspace.project_id,
        project_display_name: project.map(|project| project.name().into()),
        project_custom_name: Some(project.and_then(|project| project.custom_name.clone())),
        project_custom_icon_revision: Some(
            project.and_then(|project| project.custom_icon_revision.clone()),
        ),
        project_root_path: project.map(|project| project.root_path.clone()),
        workspace_directory: Some(workspace.cwd),
        setup_status: Some(setup.map(|stage| match stage {
            Stage::Running => CreationSnapshotWorkspaceSetupStatus::Running,
            Stage::Completed => CreationSnapshotWorkspaceSetupStatus::Completed,
            Stage::Failed => CreationSnapshotWorkspaceSetupStatus::Failed,
            Stage::Blocked => CreationSnapshotWorkspaceSetupStatus::Blocked,
        })),
        worktree_slug,
        project_kind: project.map(|project| match project.kind {
            ProjectKind::Git => CreationSnapshotWorkspaceProjectKind::Git,
            ProjectKind::NonGit => CreationSnapshotWorkspaceProjectKind::NonGit,
        }),
        workspace_kind: match workspace.kind {
            WorkspaceKind::LocalCheckout => CreationSnapshotWorkspaceWorkspaceKind::LocalCheckout,
            WorkspaceKind::Worktree => CreationSnapshotWorkspaceWorkspaceKind::Worktree,
            WorkspaceKind::Directory => CreationSnapshotWorkspaceWorkspaceKind::Directory,
        },
        name,
        title: Some(workspace.title),
        branch: Some(branch),
        base_branch: Some(workspace.base_branch),
        pinned_at: Some(workspace.pinned_at),
        labels: Some(workspace.labels).filter(|labels| !labels.is_empty()),
        metadata: Some(workspace.metadata.into_iter().collect()),
        internal: None,
        background: Some(workspace.background),
        archiving_at: Some(archiving_at),
        status: CreationSnapshotWorkspaceStatus::Done,
        waiting_on: None,
        heartbeat_count: None,
        status_entered_at: Some(None),
        activity_at: None,
        created_at: Some(workspace.created_at),
        updated_at: Some(workspace.updated_at),
        last_user_message_at: None,
        diff_stat: Some(lines.map(|lines| CreationSnapshotWorkspaceDiffStat {
            additions: number(lines.added),
            deletions: number(lines.deleted),
        })),
        scripts: Some(scripts(own)),
        github_runtime: None,
        git_runtime: git.map(|git| Some(git_runtime(git))),
        forge: None,
        forge_web: None,
        project: placement,
        sync_seq: None,
    }
}

/// A workspace in a worktree that was just made for it. Paseo shows no scripts here yet.
pub fn new_worktree(entry: Entry) -> CreationSnapshotWorkspace {
    let branch = entry.workspace.branch.clone();
    let mut described = alone(entry, vec![]);
    let nothing = || f64::from(0).into();
    // Paseo leaves these out here, and only here.
    described.branch = None;
    described.base_branch = None;
    described.updated_at = None;
    described.project = None;
    described.last_user_message_at = Some(None);
    described.status_entered_at = Some(described.created_at.clone());
    described.diff_stat = Some(Some(CreationSnapshotWorkspaceDiffStat {
        additions: nothing(),
        deletions: nothing(),
    }));
    described.git_runtime = Some(Some(CreationSnapshotWorkspaceGitRuntime {
        ahead_behind: Some(None),
        current_branch: Some(branch),
        remote_url: Some(None),
        is_paseo_owned_worktree: Some(true),
        is_dirty: Some(Some(false)),
        ahead_of_origin: Some(None),
        behind_of_origin: Some(None),
    }));
    described.github_runtime = Some(None);
    described
}

/// Where a workspace belongs, as shown beside its agents.
pub fn placement(entry: &Entry) -> Option<ProjectPlacementPayload> {
    let project = entry.project.as_ref()?;
    Some(place(&entry.workspace, project))
}

fn place(workspace: &Workspace, project: &Project) -> ProjectPlacementPayload {
    ProjectPlacementPayload {
        project_key: project.project_id.clone(),
        project_name: project.name().into(),
        workspace_name: Some(Some(workspace.name().into())),
        checkout: checkout(workspace),
    }
}

/// A workspace in a list, which also says what its agents and terminals are doing. `agents` has the
/// archived ones too, because the user wrote to them as well. `standings` are those that this
/// client saw.
pub fn listed(
    entry: Entry,
    scripts: Vec<Script>,
    agents: &[Snapshot],
    terminals: &[Shown],
    standings: &Standings,
    hosts: &CodeHosts,
) -> CreationSnapshotWorkspace {
    let mut described = workspace(entry, scripts, hosts);
    let own = agents
        .iter()
        .filter(|agent| agent.workspace_id.as_ref() == Some(&described.id))
        // The others report to whoever started them, not to the user.
        .filter(|agent| agent.visibility == Visibility::Shown);
    let last_message = own
        .clone()
        .filter_map(|agent| agent.last_user_message_at.clone());
    let last_message = last_message.max();
    let helped = agents.iter().filter(|agent| {
        agent.workspace_id.as_ref() == Some(&described.id)
            && agent.visibility != Visibility::Internal
            && agent.archived_at.is_none()
    });
    let working = helped.filter_map(|agent| agent.subagents_work_since.as_deref());
    let own = own.filter(|agent| agent.archived_at.is_none());
    let terminals = terminals.iter();
    let terminals = terminals.filter(|one| one.opened.workspace == described.id);
    let terminals: Vec<_> = terminals.filter_map(Shown::standing).collect();
    let each = own
        .clone()
        .map(|agent| (agent.standing(), agent.standing_since()))
        .chain(working.map(|since| (Standing::Running, since)))
        .chain(
            terminals
                .iter()
                .map(|(standing, since)| (*standing, since.as_str())),
        );
    let standing = each.clone().map(|(standing, _)| standing).min();
    let since = each
        .filter(|(one, _)| Some(*one) == standing)
        .map(|(_, since)| since)
        .max();
    let first = match since {
        Some(since) => Some(since.to_owned()),
        None => described.created_at.clone(),
    };
    let standing = standing.unwrap_or(Standing::Done);
    let since = standings.since(&described.id, standing, first, crate::agents::now);
    described.status_entered_at = Some(since);
    described.status = match standing {
        Standing::NeedsInput => CreationSnapshotWorkspaceStatus::NeedsInput,
        Standing::Failed => CreationSnapshotWorkspaceStatus::Failed,
        Standing::Running => CreationSnapshotWorkspaceStatus::Running,
        Standing::Waiting => CreationSnapshotWorkspaceStatus::Waiting,
        Standing::Attention => CreationSnapshotWorkspaceStatus::Attention,
        Standing::Done => CreationSnapshotWorkspaceStatus::Done,
    };
    let waits_for: usize = own.clone().map(|agent| agent.waits_for()).sum();
    let heartbeats: usize = own.map(|agent| agent.heartbeats()).sum();
    described.last_user_message_at = Some(last_message);
    described.waiting_on = i64::try_from(waits_for).ok();
    described.heartbeat_count = i64::try_from(heartbeats).ok();
    described
}

fn checkout(workspace: &Workspace) -> ProjectCheckoutLitePayload {
    let cwd = workspace.cwd.clone();
    if workspace.kind == WorkspaceKind::Directory {
        return ProjectCheckoutLitePayload::Option(Box::new(ProjectCheckoutLitePayloadOption {
            cwd,
            is_git: Default::default(),
            current_branch: (),
            remote_url: (),
            worktree_root: Some(()),
            is_paseo_owned_worktree: Default::default(),
            main_repo_root: (),
        }));
    }
    let root = workspace.worktree_root.clone();
    let root = root.unwrap_or_else(|| cwd.clone());
    if let Some(main) = &workspace.main_repo_root
        && workspace.is_paseo_owned_worktree
    {
        return ProjectCheckoutLitePayload::Option__(Box::new(ProjectCheckoutLitePayloadOption3 {
            cwd,
            is_git: Default::default(),
            current_branch: workspace.branch.clone(),
            remote_url: None,
            worktree_root: Some(root),
            is_paseo_owned_worktree: Default::default(),
            main_repo_root: main.clone(),
        }));
    }
    ProjectCheckoutLitePayload::Option_(Box::new(ProjectCheckoutLitePayloadOption2 {
        worktree_root: Some(root),
        cwd,
        is_git: Default::default(),
        current_branch: workspace.branch.clone(),
        remote_url: None,
        is_paseo_owned_worktree: Default::default(),
        main_repo_root: Some(workspace.main_repo_root.clone()),
    }))
}

fn git_runtime(git: git::Report) -> CreationSnapshotWorkspaceGitRuntime {
    let count = |count: u32| f64::from(count).into();
    let (ahead_of_origin, behind_of_origin) = match &git.upstream {
        Upstream::Tracked { distance, .. } => {
            (Some(count(distance.ahead)), Some(count(distance.behind)))
        }
        _ => (None, None),
    };
    CreationSnapshotWorkspaceGitRuntime {
        ahead_behind: Some(
            git.apart
                .map(|apart| CreationSnapshotWorkspaceGitRuntimeAheadBehind {
                    ahead: count(apart.ahead),
                    behind: count(apart.behind),
                }),
        ),
        current_branch: Some(git.branch),
        remote_url: Some(git.remote),
        is_paseo_owned_worktree: Some(git.is_ours),
        is_dirty: Some(Some(git.dirty)),
        ahead_of_origin: Some(ahead_of_origin),
        behind_of_origin: Some(behind_of_origin),
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "JavaScript has no other numbers either"
)]
pub fn number(number: u64) -> Number {
    (number as f64).into()
}
