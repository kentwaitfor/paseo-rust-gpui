//! Lets agents make, find, change and archive workspaces.

use paseo_core::agents::patch;
use paseo_core::git::Wanted;
use paseo_core::workspaces::{Wishes, Workspace, WorkspaceKind};
use paseo_protocol::{
    CreationSnapshotWorkspace as Listed, CreationSnapshotWorkspaceWorkspaceKind as ListedKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::agent_making::is_hidden;
use super::describe::Standings;
use super::lanes::Ended;
use super::new_worktrees::{self, Goal, Place, Wish};
use super::tool_requests::{Tools, given};
use super::workspace_requests::{Put, UNDONE, Warn, put_away};
use super::{requests, setup_requests};
use crate::agent_tools::{Failure, Outcome};
use crate::agents::now;
use crate::workspaces::{Cleared, Filter, OpenError, Query};

const NEEDS_WORKTREE: &str = "Worktree options require isolation worktree";

/// Where the files of a workspace are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Isolation {
    /// In a folder that was there before.
    Local,
    Worktree,
    /// In a folder that Paseo made, without a project.
    Managed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct New {
    isolation: Isolation,
    path: Option<String>,
    project_id: Option<String>,
    title: Option<String>,
    background: Option<bool>,
    metadata: Option<Map<String, Value>>,
    #[serde(flatten)]
    worktree: Worktree,
}

/// What is only for a workspace with a worktree of its own.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Worktree {
    mode: Option<Mode>,
    worktree_slug: Option<String>,
    branch_name: Option<String>,
    base_branch: Option<String>,
    branch: Option<String>,
    pr_number: Option<u64>,
    forge: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Mode {
    BranchOff,
    CheckoutBranch,
    CheckoutPr,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Search {
    query: Option<String>,
    project_id: Option<String>,
    cwd: Option<String>,
    include_background: bool,
    limit: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Which {
    workspace_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unwanted {
    workspace_id: String,
    force: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Titled {
    workspace_id: Option<String>,
    title: String,
}

/// `Some(None)` takes the title away.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edited {
    workspace_id: Option<String>,
    #[serde(default, deserialize_with = "given")]
    title: Option<Option<String>>,
    metadata: Option<Map<String, Value>>,
}

impl Worktree {
    fn is_empty(&self) -> bool {
        let Self {
            mode,
            worktree_slug,
            branch_name,
            base_branch,
            branch,
            pr_number,
            forge,
        } = self;
        let texts = [worktree_slug, branch_name, base_branch, branch, forge];
        mode.is_none() && pr_number.is_none() && texts.iter().all(|text| text.is_none())
    }

    fn goal(self) -> Result<Goal, &'static str> {
        let has_new = self.branch_name.is_some() || self.base_branch.is_some();
        match self.mode.unwrap_or(Mode::BranchOff) {
            Mode::BranchOff => {
                if self.branch.is_some() || self.pr_number.is_some() || self.forge.is_some() {
                    return Err("branch, prNumber, and forge require a checkout mode");
                }
                Ok(Goal::Branch(Wanted::New {
                    name: self.branch_name,
                    base: self.base_branch,
                }))
            }
            Mode::CheckoutBranch => {
                let branch = self.branch;
                let branch = branch.ok_or("branch is required for checkout-branch mode")?;
                if has_new || self.pr_number.is_some() || self.forge.is_some() {
                    return Err(
                        "branchName, baseBranch, prNumber, and forge are not valid for checkout-branch mode",
                    );
                }
                Ok(Goal::Branch(Wanted::Known(branch)))
            }
            Mode::CheckoutPr => {
                let number = self.pr_number;
                let number = number.ok_or("prNumber is required for checkout-pr mode")?;
                if has_new || self.branch.is_some() {
                    return Err(
                        "branchName, baseBranch, and branch are not valid for checkout-pr mode",
                    );
                }
                Ok(Goal::PullRequest {
                    number,
                    host: self.forge,
                    head: None,
                    place: Place::Itself,
                })
            }
        }
    }
}

/// What an agent hears about a workspace that it made or changed.
fn summary(workspace: &Workspace) -> Value {
    let isolation = match workspace.kind {
        WorkspaceKind::Worktree => Isolation::Worktree,
        _ if workspace.is_paseo_owned_directory || workspace.project_id.is_none() => {
            Isolation::Managed
        }
        _ => Isolation::Local,
    };
    json!({
        "workspaceId": workspace.workspace_id,
        "projectId": workspace.project_id,
        "cwd": workspace.cwd,
        "isolation": isolation,
        "kind": workspace.kind,
        "title": workspace.title,
        "background": workspace.background,
        "parentWorkspaceId": workspace.parent_workspace_id,
        "metadata": workspace.metadata,
    })
}

/// The same for one in a list, which does not say who made its folder.
fn isolation(workspace: &Listed) -> Isolation {
    match workspace.workspace_kind {
        ListedKind::Worktree => Isolation::Worktree,
        _ if workspace.project_id.is_none() => Isolation::Managed,
        _ => Isolation::Local,
    }
}

fn branch(workspace: &Listed) -> Option<&str> {
    let git = workspace.git_runtime.as_ref().and_then(Option::as_ref);
    let current = git.and_then(|git| git.current_branch.as_ref()?.as_deref());
    current.or(workspace.branch.as_ref()?.as_deref())
}

fn folder(workspace: &Listed) -> &str {
    let folder = workspace.workspace_directory.as_deref();
    let folder = folder.or(workspace.project_root_path.as_deref());
    folder.unwrap_or_default()
}

/// A workspace in a list, with what an agent needs to choose one.
fn row(workspace: &Listed) -> Value {
    let mut row = json!({
        "workspaceId": workspace.id,
        "projectId": workspace.project_id,
        "project": workspace.project_display_name,
        "name": workspace.name,
    });
    if let Some(branch) = branch(workspace).filter(|branch| !branch.is_empty()) {
        row["branch"] = branch.into();
    }
    row["cwd"] = folder(workspace).into();
    row["isolation"] = json!(isolation(workspace));
    let times = [
        &workspace.updated_at,
        &workspace.activity_at,
        &workspace.created_at,
    ];
    let updated = times.into_iter().find_map(Option::as_deref);
    row["updatedAt"] = updated.unwrap_or_default().into();
    if workspace.background == Some(true) {
        row["background"] = true.into();
    }
    if workspace
        .metadata
        .as_ref()
        .is_some_and(|notes| !notes.is_empty())
    {
        row["hasMetadata"] = true.into();
    }
    row
}

fn details(workspace: &Listed) -> Value {
    let kind = match workspace.workspace_kind {
        ListedKind::Checkout => ListedKind::LocalCheckout,
        kind => kind,
    };
    let mut details = json!({
        "workspaceId": workspace.id,
        "projectId": workspace.project_id,
        "project": workspace.project_display_name,
        "name": workspace.name,
        "title": workspace.title,
        "cwd": folder(workspace),
        "isolation": isolation(workspace),
        "kind": kind,
        "branch": branch(workspace),
        "baseBranch": workspace.base_branch,
        "background": workspace.background == Some(true),
    });
    if let Some(parent) = &workspace.parent_workspace_id {
        details["parentWorkspaceId"] = parent.as_str().into();
    }
    details["labels"] = json!(workspace.labels.as_deref().unwrap_or_default());
    details["metadata"] = json!(workspace.metadata.clone().unwrap_or_default());
    details["status"] = json!(workspace.status);
    details["activityAt"] = json!(workspace.activity_at);
    details["createdAt"] = json!(workspace.created_at);
    details["updatedAt"] = json!(workspace.updated_at);
    details["lastUserMessageAt"] = json!(workspace.last_user_message_at);
    details
}

fn text(asked: Option<String>) -> Option<String> {
    let text = asked.map(|text| text.trim().to_owned());
    text.filter(|text| !text.is_empty())
}

impl Tools {
    pub(super) async fn new_workspace(&self, asked: New) -> Result<Value, Failure> {
        let caller = self.calling().await?;
        let mut metadata = Map::new();
        patch(&mut metadata, &asked.metadata.unwrap_or_default());
        let hidden = caller.as_ref().is_some_and(is_hidden).then_some(true);
        let project = asked.project_id.clone().filter(|id| !id.is_empty());
        let parent = caller.as_ref();
        let wishes = Wishes {
            title: asked.title,
            project: project.clone(),
            metadata,
            background: asked.background.or(hidden),
            parent: parent.and_then(|caller| caller.workspace_id.clone()),
            ..Wishes::default()
        };
        let workspaces = &self.daemon.workspaces;
        let made = match asked.isolation {
            Isolation::Managed => {
                if asked.path.is_some() {
                    return Err("path cannot be set when isolation is managed"
                        .to_owned()
                        .into());
                }
                if asked.project_id.is_some() {
                    return Err("projectId cannot be set when isolation is managed"
                        .to_owned()
                        .into());
                }
                if !asked.worktree.is_empty() {
                    return Err(NEEDS_WORKTREE.to_owned().into());
                }
                workspaces.create_managed(wishes).await
            }
            Isolation::Local => {
                let cwd = self.folder(asked.path.as_deref(), caller.as_ref())?;
                let found = tokio::fs::metadata(&cwd).await;
                if !found.is_ok_and(|found| found.is_dir()) {
                    return Err(format!("Directory not found: {cwd}").into());
                }
                if !asked.worktree.is_empty() {
                    return Err(NEEDS_WORKTREE.to_owned().into());
                }
                workspaces.create(&cwd, wishes).await
            }
            Isolation::Worktree => {
                let folder = match (&asked.path, &project) {
                    (None, Some(id)) => {
                        let root = workspaces.source_folder(None, Some(id)).await;
                        root.map_err(failure)?
                    }
                    (path, _) => self.folder(path.as_deref(), caller.as_ref())?,
                };
                let name = asked.worktree.worktree_slug.clone();
                let wish = Wish {
                    folder: Some(folder),
                    name,
                    goal: asked.worktree.goal().map_err(str::to_owned)?,
                };
                new_worktrees::make(workspaces, &self.daemon.code_hosts, wish, wishes).await
            }
        };
        let made = made.map_err(failure)?.workspace;
        if asked.isolation == Isolation::Worktree {
            setup_requests::begin(&self.daemon, &made);
        }
        Ok(summary(&made))
    }

    pub(super) async fn workspaces(&self, asked: Search) -> Outcome {
        let within = text(asked.cwd);
        let wanted = Filter {
            query: asked.query.as_deref().and_then(Query::new),
            project: text(asked.project_id),
            within: within.map(|folder| self.daemon.workspaces.absolute(&folder)),
            background: asked.include_background,
            ..Filter::default()
        };
        let limit = asked.limit as usize;
        let found = requests::first_workspaces(&self.daemon, &wanted, limit).await;
        let found = found.map_err(|error| error.to_string())?;
        Ok(json!({
            "workspaces": found.rows.iter().map(row).collect::<Vec<_>>(),
            "totalCount": found.total,
            "hasMore": found.has_more,
        }))
    }

    pub(super) async fn workspace(&self, asked: Which) -> Outcome {
        let id = self.workspace_meant(asked.workspace_id).await?;
        let lists = &self.daemon.lists;
        let found = lists
            .workspace(&self.daemon, &id, &Standings::default())
            .await;
        let found = found.0.ok_or_else(|| missing(&id))?;
        Ok(details(&found))
    }

    pub(super) async fn put_workspace_away(&self, asked: Unwanted) -> Result<Value, Failure> {
        let id = asked.workspace_id;
        let found = self.daemon.workspaces.find(&id).await;
        if !found.is_some_and(|found| found.active) {
            return Err(format!("Workspace not found: {id}").into());
        }
        let force = asked.force == Some(true);
        let warn = Warn::Except(self.caller.clone());
        // No client asks for it.
        let (agents, cleared) = match put_away(&self.daemon, &id, force, warn, "").await {
            Ended::Away(Put::Away {
                agents, cleared, ..
            }) => (agents, cleared),
            Ended::Away(Put::Blocked(warnings)) => {
                let each = warnings.iter();
                let each = each.map(|warning| format!("- {}\n", warning.message));
                let each: String = each.collect();
                let text = format!("Archive blocked:\n{each}Nothing was changed.");
                let facts = json!({
                    "workspaceId": id,
                    "blocked": true,
                    "warnings": warnings,
                    "error": text,
                });
                return Err(Failure {
                    text,
                    facts: Some(facts),
                    ..Failure::default()
                });
            }
            Ended::Canceled(_) => return Err(UNDONE.to_owned().into()),
            Ended::Failed(error) => return Err(error.into()),
        };
        let mut answer = json!({
            "workspaceId": id,
            "archivedAgentIds": agents,
            "removedDirectory": matches!(cleared, Some((_, Cleared::Gone))),
        });
        if let Some((path, Cleared::Left(reason))) = cleared {
            answer["directoryLeftBehind"] = json!({ "path": path, "reason": reason });
        }
        Ok(answer)
    }

    pub(super) async fn rename_workspace(&self, asked: Titled) -> Outcome {
        let id = self.workspace_meant(asked.workspace_id).await?;
        let title = asked.title;
        let change = |workspace: &mut Workspace| workspace.title = Some(title.clone());
        self.edit_workspace(&id, change).await?;
        Ok(json!({ "success": true, "workspaceId": id, "title": title }))
    }

    pub(super) async fn update_workspace(&self, asked: Edited) -> Outcome {
        let Edited {
            workspace_id,
            title,
            metadata,
        } = asked;
        if title.is_none() && metadata.is_none() {
            return Err("Specify at least one field to update: title or metadata".into());
        }
        let id = self.workspace_meant(workspace_id).await?;
        let changed = self.edit_workspace(&id, |workspace| {
            if let Some(title) = title {
                workspace.title = title;
            }
            patch(&mut workspace.metadata, &metadata.unwrap_or_default());
        });
        Ok(summary(&changed.await?))
    }

    /// Changes a workspace that is not archived.
    async fn edit_workspace(
        &self,
        id: &str,
        change: impl FnOnce(&mut Workspace),
    ) -> Result<Workspace, String> {
        let workspaces = &self.daemon.workspaces;
        let found = workspaces.find(id).await.ok_or_else(|| missing(id))?;
        if found.workspace.archived_at.is_some() {
            return Err(format!("Workspace {id} is archived"));
        }
        let at = now();
        let edited = workspaces.edit(id, &at, |workspace| {
            change(workspace);
            workspace.updated_at.clone_from(&at);
            workspace.clone()
        });
        let edited = edited.await.map_err(|error| error.to_string())?;
        edited.ok_or_else(|| missing(id))
    }

    /// The workspace that a caller names, or else its own.
    async fn workspace_meant(&self, named: Option<String>) -> Result<String, String> {
        if let Some(named) = named {
            return Ok(named);
        }
        let caller = self.calling().await?;
        let caller = caller.ok_or("workspaceId is required outside an agent-scoped session")?;
        let own = caller.workspace_id.filter(|id| !id.is_empty());
        own.ok_or_else(|| format!("Caller agent {} has no current workspace", caller.id))
    }
}

fn failure(error: OpenError) -> Failure {
    let code = Some(error.code()).filter(|code| *code != "unknown");
    Failure {
        text: error.to_string(),
        code,
        ..Failure::default()
    }
}

fn missing(id: &str) -> String {
    format!("Workspace {id} not found")
}
