//! Opens and lists workspaces, and saves every change before it counts.

use std::collections::HashMap;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};

use paseo_core::git::Lines;
use paseo_core::workspaces::setup::Stage;
use paseo_core::workspaces::{CreateError, Project, Workspace, Workspaces};
use tokio::sync::Mutex;

use crate::adapters::files::real_path;
use crate::adapters::git;
use crate::adapters::registry::Registry;
use crate::setups::Setups;
use crate::updates::Updates;

mod changes;
mod fetching;
mod filter;
mod labels;
mod lists;
mod managed;
mod missing;
mod projects;
mod repositories;
mod roots;
mod worktrees;

pub use fetching::Kept;
pub use filter::{Filter, Query};
use labels::Labels;
pub use labels::{LabelNews, LabelsError};
pub use managed::Cleared;
use repositories::Repositories;
pub use repositories::{Looker, Reading};
pub use worktrees::{Own, Source, folder_name, own};

pub struct Directory {
    known: Mutex<Workspaces>,
    /// Locked before `known` if both are needed.
    labels: Mutex<Labels>,
    registry: Registry,
    /// The folder in which Paseo makes workspaces itself.
    managed: PathBuf,
    /// The folder with the worktrees that Paseo makes.
    worktrees: PathBuf,
    server_id: String,
    home: PathBuf,
    user_home: PathBuf,
    repositories: Repositories,
    fetches: fetching::Fetches,
    /// How far the commands came that prepare new worktrees.
    pub setups: Setups,
    /// The workspaces that are being put away, by id, and since when.
    archiving: StdMutex<HashMap<String, String>>,
    turns: worktrees::Turns,
    looks: missing::Looks,
}

/// A workspace with its project, as they are now.
pub struct Entry {
    pub workspace: Workspace,
    pub project: Option<Project>,
    /// Only for repositories that were read since the daemon started.
    pub git: Option<git::Report>,
    /// How many lines were changed there.
    pub lines: Option<Lines>,
    /// How far the commands came that prepare its worktree.
    pub setup: Option<Stage>,
    /// Neither it nor its project is archived or gone.
    pub active: bool,
    /// Since when it is being put away.
    pub archiving_at: Option<String>,
    /// Since when it was archived, if this change brought it back. Its agents were not told yet.
    pub back_since: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("Directory not found: {0}")]
    NotFound(String),
    #[error("Invalid managed workspace id: {0}")]
    BadId(String),
    #[error("Opening a projectless workspace requires a newer client")]
    NeedsNewer,
    #[error("{0}")]
    Create(#[from] CreateError),
    #[error("Cannot add a Paseo-managed workspace directory as a project")]
    Managed,
    #[error("cwd or projectId is required for a worktree-backed workspace")]
    NoSource,
    #[error("Project not found: {0}")]
    NoProject(String),
    #[error(transparent)]
    Worktree(Box<git::NotMade>),
    #[error("{0}")]
    NotUndone(String),
    #[error(transparent)]
    Note(#[from] git::UnreadNote),
    #[error("Failed to save the workspace: {0}")]
    Save(#[from] io::Error),
}

impl From<git::NotMade> for OpenError {
    fn from(error: git::NotMade) -> Self {
        Self::Worktree(Box::new(error))
    }
}

impl OpenError {
    /// What clients tell the reasons apart by.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "directory_not_found",
            Self::NoSource => "source_required",
            Self::Create(CreateError::UnknownProject(_)) => "unknown_project",
            Self::Create(CreateError::ArchivedProject(_)) => "archived_project",
            Self::Worktree(error) => error.code(),
            _ => "unknown",
        }
    }
}

/// Makes a path absolute and takes out `.` and `..`. A `~` is a folder of that name here.
pub fn resolved(path: &Path) -> String {
    let path = std::path::absolute(Path::new(".").join(path)).unwrap_or_else(|_| path.into());
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                plain.pop();
            }
            Component::CurDir => {}
            part => plain.push(part),
        }
    }
    plain.to_string_lossy().into_owned()
}

impl Directory {
    pub fn load(
        home: &Path,
        server_id: String,
        user_home: PathBuf,
        updates: Arc<Updates>,
    ) -> anyhow::Result<Self> {
        let registry = Registry::new(home);
        let mut known = registry.load()?;
        let labels = registry.load_labels(&mut known)?;
        worktrees::note_branches(known.listed(true));
        Ok(Self {
            known: Mutex::new(known),
            labels: Mutex::new(Labels::new(labels)),
            managed: home.join("workspaces"),
            worktrees: home.join("worktrees"),
            registry,
            server_id,
            home: home.to_owned(),
            user_home,
            repositories: Repositories::new(Arc::clone(&updates)),
            fetches: fetching::Fetches::default(),
            setups: Setups::new(updates),
            archiving: StdMutex::default(),
            turns: worktrees::Turns::default(),
            looks: missing::Looks::default(),
        })
    }

    /// The daemon's own folder.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Puts the user's home in the place of a `~` at the start.
    fn without_tilde(&self, asked: &str) -> PathBuf {
        match asked.strip_prefix('~') {
            Some("") => self.user_home.clone(),
            Some(rest) if rest.starts_with('/') => {
                self.user_home.join(rest.trim_start_matches('/'))
            }
            _ => asked.into(),
        }
    }

    /// Makes `~` and relative paths absolute, and takes out `.` and `..`.
    pub fn absolute(&self, asked: &str) -> String {
        self.within(Path::new("."), asked)
    }

    /// Like `absolute`, for a path that starts at `base`.
    pub fn within(&self, base: &Path, asked: &str) -> String {
        resolved(&base.join(self.without_tilde(asked)))
    }
}

#[cfg(test)]
mod tests {
    use paseo_core::workspaces::Wishes;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::starting::Start;
    use crate::updates::Update;

    fn load(base: &TestFolder) -> (Directory, tokio::sync::mpsc::UnboundedReceiver<Update>) {
        let updates = Arc::new(Updates::default());
        let (sender, heard) = tokio::sync::mpsc::unbounded_channel();
        updates.listen(move |update| sender.send(Update::clone(update)).is_ok());
        let home = base.0.join("home");
        let directory = Directory::load(&home, "srv".into(), base.0.clone(), updates);
        (directory.unwrap(), heard)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_opened_folder_is_still_known_after_a_restart() {
        let base = TestFolder::new();
        std::fs::create_dir_all(base.0.join("plain")).unwrap();
        let first = load(&base).0.open("~/plain/../plain/").await.unwrap();
        let cwd = &first.workspace.cwd;
        assert!(cwd.ends_with("/plain"), "{cwd}");
        let (again, _) = load(&base);
        let all = Filter::default();
        let listed = again.list(&all).await;
        assert_eq!((listed.len(), &listed[0].workspace), (1, &first.workspace));
        let missing = again.open("~/missing").await;
        assert!(matches!(missing, Err(OpenError::NotFound(path)) if path.ends_with("/missing")));
    }

    /// The home can be on another disk, behind a link.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_stays_while_a_workspace_uses_it_by_another_path() {
        let base = TestFolder::new();
        let disk = base.0.join("disk");
        std::fs::create_dir(&disk).unwrap();
        std::os::unix::fs::symlink(&disk, base.0.join("home")).unwrap();
        let (directory, _) = load(&base);
        let one = directory.create_managed(Wishes::default()).await.unwrap();
        let one = one.workspace;
        let below = Path::new(&real_path(&one.cwd)).join("below");
        std::fs::create_dir(&below).unwrap();
        let there = below.to_string_lossy();
        let other = directory.create(&there, Wishes::default()).await;
        let other = other.unwrap().workspace;
        assert!(!other.cwd.starts_with(&one.cwd), "{}", other.cwd);
        let at = "2026-01-01T00:00:00.000Z";
        let id = &one.workspace_id;
        directory.archive(id, at, None).await.unwrap();
        assert_eq!(directory.clear_away(&one, true).await, None);

        // Nobody can tell where a link to nowhere leads, so the folder stays.
        std::fs::remove_dir(&below).unwrap();
        std::os::unix::fs::symlink(base.0.join("nowhere"), &below).unwrap();
        assert_eq!(directory.clear_away(&one, true).await, None);
        assert!(Path::new(&one.cwd).is_dir());

        let id = &other.workspace_id;
        directory.archive(id, at, None).await.unwrap();
        assert_eq!(directory.clear_away(&one, true).await, Some(Cleared::Gone));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_workspace_without_a_project_has_a_folder_that_goes_with_it() {
        let base = TestFolder::new();
        let (directory, _) = load(&base);
        let wishes = |id: &str| Wishes {
            id: Some(id.into()),
            ..Wishes::default()
        };
        for bad in ["wks_../0123456789abc", "wks_0123", "wks_0123456789ABCDEF"] {
            let refused = directory.create_managed(wishes(bad)).await;
            assert!(matches!(refused, Err(OpenError::BadId(id)) if id == bad));
        }
        let made = directory.create_managed(Wishes::default()).await.unwrap();
        let mut one = made.workspace;
        assert_eq!((one.name(), &one.project_id), ("New workspace", &None));
        assert!(one.is_paseo_owned_directory && Path::new(&one.cwd).is_dir());
        let opened = directory.open(&one.cwd).await.unwrap();
        assert_eq!(opened.workspace.workspace_id, one.workspace_id);
        assert_eq!(directory.projects().await, []);

        // Its folder goes with the last workspace in there.
        let second = directory.create(&one.cwd, Wishes::default()).await.unwrap();
        let second = second.workspace;
        assert_eq!(second.name(), "New workspace");
        assert!(second.is_paseo_owned_directory && second.project_id.is_none());
        let both = [one.workspace_id.clone(), second.workspace_id.clone()];
        assert_eq!(directory.goes_with(&one, &both[..1]).await, None);
        assert!(directory.goes_with(&one, &both).await.is_some());
        directory
            .archive(&second.workspace_id, "2026-01-01T00:00:00.000Z", None)
            .await
            .unwrap();

        assert_eq!(directory.clear_away(&one, true).await, None, "still in use");
        directory
            .archive(&one.workspace_id, "2026-01-01T00:00:00.000Z", None)
            .await
            .unwrap();
        let file = Path::new(&one.cwd).join("file");
        std::fs::write(&file, "").unwrap();
        let left = Cleared::Left("The workspace folder is not empty.".into());
        assert_eq!(directory.clear_away(&one, false).await, Some(left));
        assert!(file.exists());
        assert_eq!(directory.clear_away(&one, true).await, Some(Cleared::Gone));
        assert!(!Path::new(&one.cwd).exists());

        // A link, a folder elsewhere and one deeper inside are not Paseo's to delete.
        let elsewhere = base.0.join("wks_0123456789abcdef");
        std::fs::create_dir(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &one.cwd).unwrap();
        assert_eq!(directory.made_for(&one), None);
        for path in [elsewhere.clone(), Path::new(&one.cwd).join("deeper")] {
            one.cwd = path.to_string_lossy().into_owned();
            assert_eq!(directory.made_for(&one), None);
        }
        assert!(elsewhere.exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn clients_hear_what_git_says_only_if_it_is_new() {
        let base = TestFolder::new();
        let repo = base.0.join("repo").to_string_lossy().into_owned();
        let git = |args: &[&str]| {
            let person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
            let made = std::process::Command::new("git")
                .args(person)
                .args(args)
                .start();
            assert!(made.unwrap().wait().unwrap().success());
        };
        git(&["init", "--quiet", "--initial-branch", "work", &repo]);
        git(&[
            "-C",
            &repo,
            "commit",
            "--quiet",
            "--allow-empty",
            "--message",
            "one",
        ]);
        let id = load(&base).0.open(&repo).await.unwrap();
        let id = id.workspace.workspace_id;

        let (again, mut heard) = load(&base);
        assert_eq!(again.list(&Filter::default()).await[0].git, None);
        assert_eq!(again.read_folder(&repo).await, Reading::New);
        assert_eq!(heard.recv().await, Some(Update::Checkout(repo.clone())));
        assert_eq!(heard.recv().await, Some(Update::Workspace(id.clone())));
        assert_eq!(again.read_folder(&repo).await, Reading::Same);
        assert!(heard.try_recv().is_err());
        let git = again.find(&id).await.unwrap().git.unwrap();
        assert_eq!((git.branch.as_deref(), git.dirty), (Some("work"), false));

        std::fs::write(base.0.join("repo/new"), "").unwrap();
        again.read_again(&repo).await;
        heard.recv().await.unwrap();
        assert!(again.find(&id).await.unwrap().git.unwrap().dirty);
    }
}
