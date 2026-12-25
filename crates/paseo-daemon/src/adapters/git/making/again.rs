//! Makes a worktree again that was deleted when its workspace was archived.

use std::path::{Path, PathBuf};

use paseo_core::git::{Note, Refs, free_name};

use serde_json::Value;

use super::super::command::{Call, Failure, run};
use super::super::notes::UnreadNote;
use super::super::worktrees::real;
use super::super::{read_refs, removing};
use super::{
    NotMade, check, copy_settings, current, first_folder, folder_of, get, refresh, start,
    write_note,
};

/// What a worktree had checked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tip {
    Branch(String),
    Commit(String),
}

/// A worktree that is gone, as it was saved.
#[derive(Debug, Clone, Copy)]
pub struct Again<'a> {
    /// The first folder of its repository.
    pub repository: &'a str,
    /// Older versions did not save this.
    pub root: Option<&'a str>,
    /// The folder in it that somebody worked in.
    pub cwd: &'a str,
    pub tip: Option<&'a Tip>,
    pub base: Option<&'a str>,
    /// Where its files came from, if the user does not trust them.
    pub untrusted: Option<&'a Value>,
}

struct Plan {
    args: Vec<String>,
    branch: Option<String>,
    base: String,
    known: Option<String>,
}

/// Makes the worktree at the same place. `all` has the worktrees that Paseo made. Undoes it if the folder that
/// somebody worked in is not there.
pub async fn make_again(gone: Again<'_>, all: &Path) -> Result<(), NotMade> {
    let repository = gone.repository;
    let plan = plan(&gone).await?;
    let mut note = Note::again(plan.branch.as_deref(), &plan.base, plan.known.as_deref());
    if let Some(source) = gone.untrusted {
        let marked = note.from_untrusted(source).map_err(UnreadNote::from);
        note = marked.map_err(Failure::from)?;
    }
    // Git still has the folder in its list if somebody else deleted it.
    let prune = Call::new(repository, &["worktree", "prune"]).changes();
    let _ = prune.run().await;
    if let Plan {
        branch: Some(branch),
        ..
    } = &plan
        && is_used(repository, branch).await?
    {
        return Err(NotMade::InUse(branch.clone()));
    }
    let root = root(&gone, all).await?;
    if let Some(above) = root.parent() {
        tokio::fs::create_dir_all(above).await?;
    }
    let root = root.to_string_lossy();
    let args: Vec<&str> = plan.args.iter().map(String::as_str).collect();
    let add = Call::new(repository, &["worktree", "add", &root]).and(&args);
    add.changes().run().await?;
    let made = real(&root);
    write_note(&made, &note).await?;
    copy_settings(repository, &made).await?;
    let below = Path::new(gone.cwd).strip_prefix(&*root);
    let cwd = below.map(|below| Path::new(&made).join(below));
    let error = match cwd {
        Err(_) => NotMade::Outside(gone.cwd.to_owned()),
        Ok(cwd) if !cwd.is_dir() => NotMade::FolderGone(text(&cwd)),
        Ok(cwd) if real(gone.cwd) != real(&text(&cwd)) => NotMade::Elsewhere {
            wanted: gone.cwd.to_owned(),
            got: text(&cwd),
        },
        Ok(_) => return Ok(()),
    };
    let _ = removing::keep_commit(&made).await;
    Err(match removing::erase(repository, &made).await {
        Ok(()) => error,
        Err(also) => std::io::Error::other(format!("{error}; rollback also failed: {also}")).into(),
    })
}

fn text(path: &Path) -> String {
    path.to_string_lossy()
        .trim_end_matches(std::path::MAIN_SEPARATOR)
        .to_owned()
}

/// Where the worktree was.
async fn root(gone: &Again<'_>, all: &Path) -> Result<PathBuf, NotMade> {
    if let Some(root) = gone.root {
        return Ok(root.into());
    }
    let mut below = Path::new(gone.cwd).strip_prefix(all).into_iter().flatten();
    if let (Some(repository), Some(name)) = (below.next(), below.next()) {
        return Ok(all.join(repository).join(name));
    }
    // Paseo would make it below its own folder, and then find that this is another place.
    let folder = folder_of(&first_folder(gone.repository).await, all);
    let name = Path::new(gone.cwd).file_name().unwrap_or_default();
    Err(NotMade::Elsewhere {
        wanted: gone.cwd.to_owned(),
        got: text(&folder.join(name)),
    })
}

async fn is_used(repository: &str, branch: &str) -> Result<bool, NotMade> {
    let list = ["worktree", "list", "--porcelain", "-z"];
    let list = run(repository, &list).await?.text();
    let line = format!("branch refs/heads/{branch}");
    Ok(list.split('\0').any(|one| one == line))
}

async fn plan(gone: &Again<'_>) -> Result<Plan, NotMade> {
    let repository = gone.repository;
    let refs = read_refs(repository).await?;
    match gone.tip {
        Some(Tip::Branch(branch)) => {
            let known = match gone.base {
                Some(base) => start(repository, &refs, base).await.ok(),
                None => None,
            };
            check(repository, branch).await?;
            if !refs.has_local(branch) {
                get(repository, &refs, branch).await?;
            }
            Ok(Plan {
                args: vec![branch.clone()],
                branch: Some(branch.clone()),
                base: known
                    .clone()
                    .or(gone.base.map(str::to_owned))
                    .unwrap_or_else(|| branch.clone()),
                known,
            })
        }
        Some(Tip::Commit(commit)) => {
            let base = base(gone, &refs).await?;
            refresh(repository, &refs, &base).await;
            Ok(Plan {
                args: ["--detach", commit].map(str::to_owned).into(),
                branch: None,
                known: Some(base.clone()),
                base,
            })
        }
        None => {
            let id = uuid::Uuid::new_v4().simple().to_string();
            let base = base(gone, &refs).await?;
            refresh(repository, &refs, &base).await;
            let branch = free_name(&format!("restored/{}", &id[..8]), &refs.locals());
            Ok(Plan {
                args: ["-b", &branch, "--no-track", &base]
                    .map(str::to_owned)
                    .into(),
                branch: Some(branch),
                known: Some(base.clone()),
                base,
            })
        }
    }
}

/// The base that was saved, or the main branch if that is gone.
async fn base(gone: &Again<'_>, refs: &Refs) -> Result<String, NotMade> {
    if let Some(base) = gone.base
        && let Ok(found) = start(gone.repository, refs, base).await
    {
        return Ok(found);
    }
    let current = current(gone.repository).await;
    let main = refs.base(current.as_deref());
    main.map(|main| main.reference).ok_or(NotMade::NoBaseLeft)
}
