//! What happens to the files of a workspace that is archived. Only what the daemon made for it is deleted, and only
//! when no other workspace needs it.

use std::path::Path;
use std::time::Instant;

use paseo_core::project_config::{teardown, teardown_limit};
use paseo_core::workspaces::Workspace;

use super::Daemon;
use super::lanes::Cancel;
use crate::adapters::files::real_path;
use crate::adapters::git::{self, Loss, NotRemoved};
use crate::adapters::project_command::{self, End};
use crate::workspaces::{Cleared, Own, own};

/// What would be lost with a workspace.
pub enum Lost {
    Nothing,
    /// So many files and folders in a folder that was made for it.
    Items(usize),
    /// What is not committed in its worktree.
    Changes(Loss),
    Unknown(NotRemoved),
}

/// Why its files are still there, although it is archived.
#[derive(Debug)]
pub enum Stopped {
    /// Somebody wants it back.
    Canceled,
    Failed(String),
}

/// What is lost if `workspace` is archived together with all that are `leaving`.
pub async fn loss(daemon: &Daemon, workspace: &Workspace, leaving: &[String]) -> Lost {
    let workspaces = &daemon.workspaces;
    if let Some(own) = own(workspace) {
        return loss_of_worktree(daemon, &own, leaving).await;
    }
    let folder = workspaces.goes_with(workspace, leaving).await;
    let read = folder.and_then(|folder| std::fs::read_dir(folder).ok());
    match read.map_or(0, Iterator::count) {
        0 => Lost::Nothing,
        count => Lost::Items(count),
    }
}

/// The same for a worktree.
pub async fn loss_of_worktree(daemon: &Daemon, own: &Own, leaving: &[String]) -> Lost {
    if daemon.workspaces.needs(&own.root, leaving).await {
        return Lost::Nothing;
    }
    match git::loss(&own.root).await {
        Ok(None) => Lost::Nothing,
        Ok(Some(loss)) => Lost::Changes(loss),
        Err(error) => Lost::Unknown(error),
    }
}

/// Clears away what was made for an archived workspace. Returns the folder and what became of it, or `None` if there
/// is nothing that goes with it. `force` also deletes what would be lost.
pub async fn clear(
    daemon: &Daemon,
    workspace: &Workspace,
    force: bool,
    cancel: &Cancel,
) -> Result<Option<(String, Cleared)>, Stopped> {
    let workspaces = &daemon.workspaces;
    let Some(own) = own(workspace) else {
        if cancel.is_wanted() {
            return Err(Stopped::Canceled);
        }
        let cleared = workspaces.clear_away(workspace, force).await;
        return Ok(cleared.map(|cleared| (workspace.cwd.clone(), cleared)));
    };
    // The commands of one that was archived before ran at that time.
    let leaving = workspace.archived_at.is_none().then_some(workspace);
    clear_worktree(daemon, &own, leaving.as_slice(), force, cancel).await
}

/// Deletes a worktree after its last workspaces were archived. `leaving` are those that were archived just now.
pub async fn clear_worktree(
    daemon: &Daemon,
    own: &Own,
    leaving: &[&Workspace],
    force: bool,
    cancel: &Cancel,
) -> Result<Option<(String, Cleared)>, Stopped> {
    let workspaces = &daemon.workspaces;
    let left = |why: String| {
        tracing::warn!(%why, folder = own.root, "a worktree is left");
        Ok(Some((own.root.clone(), Cleared::Left(why))))
    };
    if Path::new(&own.root).exists() {
        let mut folders: Vec<&str> = vec![];
        for workspace in leaving {
            if !folders.contains(&&*workspace.cwd) {
                folders.push(&workspace.cwd);
            }
        }
        for cwd in folders {
            // Paseo does this also if another workspace still works there.
            if let Some(why) = tear_down(daemon, cwd, own, cancel).await? {
                return left(why);
            }
        }
    }
    if workspaces.needs(&own.root, &[]).await {
        return Ok(None);
    }
    // The last chance to keep it.
    if cancel.is_wanted() {
        return Err(Stopped::Canceled);
    }
    match workspaces.delete_worktree(own, force).await {
        Ok(()) => Ok(Some((own.root.clone(), Cleared::Gone))),
        Err(error) => left(error.to_string()),
    }
}

/// Runs the commands that a project wants before a worktree is deleted. Returns why the worktree has to stay, if
/// one of them failed.
async fn tear_down(
    daemon: &Daemon,
    cwd: &str,
    own: &Own,
    cancel: &Cancel,
) -> Result<Option<String>, Stopped> {
    let Own { root, repository } = own;
    if daemon.workspaces.is_untrusted(root).await {
        return Ok(None);
    }
    if cancel.is_wanted() {
        return Err(Stopped::Canceled);
    }
    // Somebody can open it by another spelling of its path, or through a link.
    if !Path::new(cwd).starts_with(root) && !Path::new(&real_path(cwd)).starts_with(real_path(root))
    {
        let error = format!("Worktree teardown cwd is outside the worktree: {cwd}");
        return Err(Stopped::Failed(error));
    }
    let config = daemon.scripts.configs.now(cwd).await;
    let config = config.map_err(Stopped::Failed)?;
    let commands = teardown(&config);
    if commands.is_empty() {
        return Ok(None);
    }
    let mut variables = vec![
        ("PASEO_SOURCE_CHECKOUT_PATH", repository.to_owned()),
        ("PASEO_ROOT_PATH", repository.to_owned()),
        ("PASEO_WORKTREE_PATH", root.to_owned()),
        ("PASEO_BRANCH_NAME", git::branch_or_folder(root).await),
    ];
    let note = git::note_of(root).await.unwrap_or_default();
    let port = note["runtime"]["worktreePort"].as_u64();
    variables.extend(port.map(|port| ("PASEO_WORKTREE_PORT", port.to_string())));
    let limit = teardown_limit(&config);
    let begun = Instant::now();
    for command in commands {
        let rest = limit.saturating_sub(begun.elapsed());
        let why = match project_command::run(&command, cwd, &variables, rest).await {
            End::Ended { code: Some(0), .. } => continue,
            End::Ended { errors, .. } => errors,
            End::TookTooLong => format!("Timed out after {}s", limit.as_secs_f64()),
        };
        let why = format!("Worktree teardown command failed: {command}\n{why}");
        return Ok(Some(why.trim().to_owned()));
    }
    Ok(None)
}
