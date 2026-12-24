//! Opens and lists workspaces, and saves every change before it counts.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use futures_util::future::join_all;
use indexmap::IndexMap;
use paseo_core::search::{Closeness, Search};
use paseo_core::workspaces::{
    Folder, Project, ProjectError, Resident, Surroundings, Wishes, Workspace, WorkspaceKind,
    Workspaces,
};
use serde_json::{Map, Value};
use tokio::sync::Mutex;

use crate::adapters::git;
use crate::adapters::registry::Registry;
use crate::updates::{Update, Updates};

/// Repositories to read at the same time.
const READS_AT_ONCE: usize = 8;

pub struct Directory {
    known: Mutex<Workspaces>,
    registry: Registry,
    /// The folder in which Paseo makes workspaces itself.
    managed: PathBuf,
    server_id: String,
    home: PathBuf,
    user_home: PathBuf,
    repositories: Arc<Repositories>,
    /// The workspaces that are being put away, by id, and since when.
    archiving: StdMutex<HashMap<String, String>>,
}

/// What the repository of each workspace, by id, looked like when it was last read.
struct Repositories {
    seen: StdMutex<HashMap<String, git::State>>,
    updates: Arc<Updates>,
}

/// The workspaces that a client wants to see.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub project: Option<String>,
    pub prefix: String,
    pub background: bool,
    /// Only what works in this folder, as an absolute path.
    pub within: Option<String>,
    pub query: Option<Query>,
}

/// What a client looks for in the names of workspaces.
#[derive(Debug, Clone)]
pub struct Query {
    pub text: String,
    pub search: Search,
}

impl Query {
    /// `None` if there is nothing to look for.
    pub fn new(text: &str) -> Option<Self> {
        Some(Self {
            text: text.trim().to_owned(),
            search: Search::new(text)?,
        })
    }
}

impl Filter {
    pub fn fits(&self, entry: &Entry) -> bool {
        self.closeness(entry).is_some()
    }

    /// How well a workspace fits, or `None` if the client does not want it.
    pub fn closeness(&self, entry: &Entry) -> Option<Closeness> {
        let workspace = &entry.workspace;
        let id = &workspace.workspace_id;
        // A client that names a hidden workspace wants to see it.
        let named = self.query.as_ref().is_some_and(|query| query.text == *id);
        let project = &self.project;
        let within = |folder: &String| Path::new(&workspace.cwd).starts_with(folder);
        let wanted = (self.background || !workspace.background || named)
            && id.starts_with(&self.prefix)
            && (project.is_none() || workspace.project_id == *project)
            && self.within.as_ref().is_none_or(within);
        if !wanted {
            return None;
        }
        let Some(query) = &self.query else {
            return Some(Closeness::Word);
        };
        let git = entry.git.as_ref().and_then(|git| git.branch.as_deref());
        let project = entry.project.as_ref().map(Project::name);
        let labels = workspace.extra.get("labels").and_then(Value::as_array);
        let mut names = vec![
            workspace.name(),
            git.or(workspace.branch.as_deref()).unwrap_or_default(),
            project.unwrap_or_default(),
            workspace.project_id.as_deref().unwrap_or_default(),
            &workspace.cwd,
            id,
        ];
        names.extend(labels.into_iter().flatten().filter_map(Value::as_str));
        let facts = facts(&workspace.metadata);
        names.extend(facts.iter().map(String::as_str));
        query.search.closeness(&names)
    }
}

/// The first values of the notes that others keep on a workspace, issues before all else.
fn facts(notes: &Map<String, Value>) -> Vec<String> {
    const MOST: usize = 64;
    fn collect(value: &Value, depth: u8, facts: &mut Vec<String>) {
        if facts.len() >= MOST {
            return;
        }
        match value {
            Value::Null => {}
            Value::Array(values) if depth < 2 => {
                values.iter().for_each(|one| collect(one, depth + 1, facts));
            }
            Value::Object(values) if depth < 2 => {
                values
                    .values()
                    .for_each(|one| collect(one, depth + 1, facts));
            }
            Value::Array(_) | Value::Object(_) => {}
            Value::String(text) if text.trim().is_empty() => {}
            Value::String(text) => facts.push(text.trim().to_owned()),
            Value::Number(_) | Value::Bool(_) => facts.push(value.to_string()),
        }
    }
    let mut facts = vec![];
    let others = notes.iter().filter(|(name, _)| *name != "issues");
    let ordered = notes.get("issues").into_iter();
    for value in ordered.chain(others.map(|(_, value)| value)) {
        collect(value, 0, &mut facts);
    }
    facts
}

/// A workspace with its project, as they are now.
pub struct Entry {
    pub workspace: Workspace,
    pub project: Option<Project>,
    /// Only for repositories that were read since the daemon started.
    pub git: Option<git::State>,
    /// Neither it nor its project is archived or gone.
    pub active: bool,
    /// Since when it is being put away.
    pub archiving_at: Option<String>,
}

impl Repositories {
    /// Reads a repository, and tells clients if it is not as before.
    async fn read(&self, workspace: &Workspace) {
        if workspace.kind == WorkspaceKind::Directory {
            return;
        }
        let Some(state) = git::state(&workspace.cwd).await else {
            return;
        };
        let before = self
            .seen()
            .insert(workspace.workspace_id.clone(), state.clone());
        if before.as_ref() != Some(&state) {
            let id = workspace.workspace_id.clone();
            self.updates.publish(Update::Workspace(id));
        }
    }

    async fn read_all(&self, workspaces: &[Workspace]) {
        for some in workspaces.chunks(READS_AT_ONCE) {
            join_all(some.iter().map(|workspace| self.read(workspace))).await;
        }
    }

    fn seen(&self) -> std::sync::MutexGuard<'_, HashMap<String, git::State>> {
        // Every change is a single step, so the map is whole after a panic.
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("Directory not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Project(#[from] ProjectError),
    #[error("Failed to save the workspace: {0}")]
    Save(#[from] io::Error),
}

impl Directory {
    pub fn load(
        home: &Path,
        server_id: String,
        user_home: PathBuf,
        updates: Arc<Updates>,
    ) -> anyhow::Result<Self> {
        let registry = Registry::new(home);
        Ok(Self {
            known: Mutex::new(registry.load()?),
            managed: home.join("workspaces"),
            registry,
            server_id,
            home: home.to_owned(),
            user_home,
            repositories: Arc::new(Repositories {
                seen: StdMutex::default(),
                updates,
            }),
            archiving: StdMutex::default(),
        })
    }

    pub async fn open(&self, asked: &str) -> Result<Entry, OpenError> {
        self.change(
            asked,
            |known, folder, around| Ok(known.open(folder, around)),
        )
        .await
    }

    /// Opens a folder. `title` is for the workspace if the folder had none.
    pub async fn open_titled(
        &self,
        asked: &str,
        title: Option<String>,
    ) -> Result<Entry, OpenError> {
        self.change(asked, |known, folder, around| {
            let before = known.workspaces.len();
            let id = known.open(folder, around);
            if known.workspaces.len() > before
                && let Some(new) = known
                    .workspaces
                    .iter_mut()
                    .find(|new| new.workspace_id == id)
            {
                new.title = title;
            }
            Ok(id)
        })
        .await
    }

    /// Makes a new workspace, also if the folder has one already.
    pub async fn create(&self, asked: &str, wishes: Wishes) -> Result<Entry, OpenError> {
        self.change(asked, |known, folder, around| {
            Ok(known.create(folder, around, wishes)?)
        })
        .await
    }

    /// Looks at a folder, changes what is known, and saves it.
    async fn change(
        &self,
        asked: &str,
        change: impl FnOnce(&mut Workspaces, &Folder, &Surroundings) -> Result<String, OpenError>,
    ) -> Result<Entry, OpenError> {
        let path = self.absolute(asked);
        let is_folder = tokio::fs::metadata(&path)
            .await
            .is_ok_and(|found| found.is_dir());
        if !is_folder {
            return Err(OpenError::NotFound(path));
        }
        let checkout = git::checkout(&path).await;
        let real = real_path(&path);
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let id = change(
            &mut next,
            &Folder {
                path: &path,
                real_path: &real,
                checkout: &checkout,
            },
            &Surroundings {
                now: &format!("{:.3}", jiff::Timestamp::now()),
                ..self.around()
            },
        )?;
        let projects = changed_projects(&known, &next);
        self.save(&mut known, next)?;
        let entry = self.entry(&known, &id).ok_or(OpenError::NotFound(path))?;
        drop(known);
        self.repositories.read(&entry.workspace).await;
        let updates = &self.repositories.updates;
        for project in projects {
            updates.publish(Update::Project(project));
        }
        updates.publish(Update::Workspace(id));
        // The answer has only what is saved, like Paseo's. Lists and updates have the rest.
        Ok(Entry { git: None, ..entry })
    }

    /// Saves what is known if it changed. The lock is held meanwhile, so that saves cannot overtake
    /// each other.
    fn save(&self, known: &mut Workspaces, next: Workspaces) -> io::Result<()> {
        if next != *known {
            tokio::task::block_in_place(|| self.registry.save(&next))?;
            *known = next;
        }
        Ok(())
    }

    /// Gives a workspace a title of its own, or takes that away. `false` if there is no such
    /// workspace.
    pub async fn rename(&self, id: &str, title: Option<String>, at: &str) -> io::Result<bool> {
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let mut workspaces = next.workspaces.iter_mut();
        let Some(workspace) = workspaces.find(|one| one.workspace_id == id) else {
            return Ok(false);
        };
        workspace.title = title;
        workspace.updated_at = at.into();
        self.save(&mut known, next)?;
        drop(known);
        self.publish(Update::Workspace(id.into()));
        Ok(true)
    }

    /// Puts a workspace away. Its folder stays as it is.
    pub async fn archive(&self, id: &str, at: &str) -> io::Result<()> {
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        if next.archive(id, at) {
            self.save(&mut known, next)?;
            drop(known);
            self.publish(Update::Workspace(id.into()));
        }
        Ok(())
    }

    /// Brings an archived workspace back if its folder is still there. Returns since when it was
    /// away, or `None` if nothing changed.
    pub async fn bring_back(&self, id: &str) -> Result<Option<String>, OpenError> {
        let folder = {
            let known = self.known.lock().await;
            let mut workspaces = known.workspaces.iter();
            let found = workspaces.find(|one| one.workspace_id == id);
            match found.filter(|one| one.archived_at.is_some()) {
                Some(workspace) => workspace.cwd.clone(),
                None => return Ok(None),
            }
        };
        let mut since = None;
        let changed = self.change(&folder, |known, folder, around| {
            since = known.bring_back(id, folder, around);
            Ok(id.into())
        });
        match changed.await {
            Ok(_) => Ok(since),
            Err(OpenError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Shows to clients that these workspaces are being put away, since `at`, or no longer.
    pub fn show_archiving(&self, ids: &[String], at: Option<&str>) {
        {
            // Every change is a single step, so the map is whole after a panic.
            let archiving = self.archiving.lock();
            let mut archiving = archiving.unwrap_or_else(PoisonError::into_inner);
            for id in ids {
                match at {
                    Some(at) => archiving.insert(id.clone(), at.into()),
                    None => archiving.remove(id),
                };
            }
        }
        for id in ids {
            self.publish(Update::Workspace(id.clone()));
        }
    }

    /// The active workspaces of a project, in the order in which they can be put away.
    pub async fn of_project(&self, id: &str) -> Vec<Workspace> {
        let known = self.known.lock().await;
        known.of_project(id).into_iter().cloned().collect()
    }

    /// Forgets a project. `workspaces` were in it, and clients hear that they are gone with it.
    pub async fn remove_project(&self, id: &str, workspaces: Vec<String>) -> io::Result<()> {
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        next.remove_project(id);
        let was_known = next != *known;
        self.save(&mut known, next)?;
        drop(known);
        if was_known {
            self.publish(Update::Project(id.into()));
        }
        self.publish(Update::ProjectRemoved {
            project: id.into(),
            workspaces,
        });
        Ok(())
    }

    fn publish(&self, update: Update) {
        self.repositories.updates.publish(update);
    }

    fn around(&self) -> Surroundings<'_> {
        Surroundings {
            server_id: &self.server_id,
            now: "",
            real_path: &real_path,
            random_id: &|| format!("{:016x}", rand::random::<u64>()),
        }
    }

    /// Makes workspaces and projects for the folders of agents, if the files with those are not
    /// there yet. Folders that are gone get none.
    pub async fn make_first(&self, residents: &[Resident]) -> Result<(), OpenError> {
        if self.registry.is_complete() {
            return Ok(());
        }
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let managed = real_path(&self.managed.to_string_lossy());
        // From when to when agents worked in each folder.
        let mut folders: IndexMap<String, (&Resident, &str, &str)> = IndexMap::new();
        for one in residents {
            let real = real_path(&one.cwd);
            let inside = |managed: &Path| Path::new(&one.cwd).starts_with(managed);
            if !known.wants_place(one)
                || inside(&self.managed)
                || Path::new(&real).starts_with(&managed)
                || !Path::new(&real).is_dir()
            {
                continue;
            }
            let (created, updated) = (one.created_at.as_str(), one.updated_at.as_str());
            let (_, since, until) = folders.entry(real).or_insert((one, created, updated));
            *since = created.min(since);
            *until = updated.max(until);
        }
        for (real, (one, since, until)) in &folders {
            let folder = Folder {
                path: &one.cwd,
                real_path: real,
                checkout: &git::checkout(&one.cwd).await,
            };
            next.place(&folder, since, until, &self.around());
        }
        self.save(&mut known, next)?;
        Ok(())
    }

    /// The workspace of an agent that does not name one.
    pub async fn owner(&self, resident: &Resident) -> Option<String> {
        let known = self.known.lock().await;
        let owner = known.owner(resident, &self.user_home.to_string_lossy());
        owner.map(str::to_owned)
    }

    /// The ids of all workspaces that are not archived.
    pub async fn active(&self) -> HashSet<String> {
        let known = self.known.lock().await;
        let active = known.listed(true).into_iter();
        active
            .map(|workspace| workspace.workspace_id.clone())
            .collect()
    }

    /// Whether an agent in this workspace has a place in lists. It has none after its workspace or
    /// the project of that was deleted.
    pub async fn has(&self, workspace: Option<&str>) -> bool {
        let Some(id) = workspace else { return false };
        placed(&*self.known.lock().await).any(|known| known == id)
    }

    /// The ids of all workspaces that [`Directory::has`].
    pub async fn all(&self) -> HashSet<String> {
        placed(&*self.known.lock().await)
            .map(str::to_owned)
            .collect()
    }

    /// The ids of the workspaces that only show when a client asks for them.
    pub async fn hidden(&self) -> HashSet<String> {
        let known = self.known.lock().await;
        let hidden = known.workspaces.iter().filter(|one| one.background);
        hidden.map(|one| one.workspace_id.clone()).collect()
    }

    /// How many projects and workspaces are not archived, and how many there are in all.
    pub async fn counts(&self) -> ((usize, usize), (usize, usize)) {
        let known = self.known.lock().await;
        let projects = known.projects.iter();
        let active = projects.filter(|project| project.archived_at.is_none());
        let workspaces = known.workspaces.iter();
        let in_use = workspaces.filter(|workspace| workspace.archived_at.is_none());
        (
            (active.count(), known.projects.len()),
            (in_use.count(), known.workspaces.len()),
        )
    }

    /// Every project that is not archived.
    pub async fn projects(&self) -> Vec<Project> {
        let known = self.known.lock().await;
        let active = known.projects.iter();
        active
            .filter(|project| project.archived_at.is_none())
            .cloned()
            .collect()
    }

    /// A project that is not archived.
    pub async fn project(&self, id: &str) -> Option<Project> {
        let known = self.known.lock().await;
        let project = known.project(id);
        project.filter(|one| one.archived_at.is_none()).cloned()
    }

    /// The projects that have no workspace which passes the filter's rule about the background.
    pub async fn empty_projects(&self, filter: &Filter) -> Vec<Project> {
        let known = self.known.lock().await;
        let empty = known.empty_projects(filter.background).into_iter();
        let wanted = filter.project.as_deref();
        empty
            .filter(|project| wanted.is_none_or(|id| id == project.project_id))
            .cloned()
            .collect()
    }

    /// A workspace with its project.
    pub async fn find(&self, id: &str) -> Option<Entry> {
        self.entry(&*self.known.lock().await, id)
    }

    /// Workspaces that pass the filter, the newest first.
    pub async fn list(&self, filter: &Filter) -> Vec<Entry> {
        let known = self.known.lock().await;
        let listed = known.listed(true).into_iter();
        listed
            .map(|workspace| self.entry_of(&known, workspace))
            .filter(|entry| filter.fits(entry))
            .collect()
    }

    /// Reads the repositories of workspaces that a client got. This happens afterwards, so that a
    /// list never waits for Git.
    pub fn look_at(&self, shown: Vec<Workspace>) {
        let repositories = Arc::clone(&self.repositories);
        tokio::spawn(async move { repositories.read_all(&shown).await });
    }

    fn entry(&self, known: &Workspaces, id: &str) -> Option<Entry> {
        let mut workspaces = known.workspaces.iter();
        let workspace = workspaces.find(|workspace| workspace.workspace_id == id)?;
        Some(self.entry_of(known, workspace))
    }

    fn entry_of(&self, known: &Workspaces, workspace: &Workspace) -> Entry {
        let id = &workspace.workspace_id;
        let project = workspace.project_id.as_deref();
        Entry {
            workspace: workspace.clone(),
            project: project.and_then(|id| known.project(id)).cloned(),
            git: self.repositories.seen().get(id).cloned(),
            active: known.is_active(workspace),
            archiving_at: {
                let archiving = self.archiving.lock();
                let archiving = archiving.unwrap_or_else(PoisonError::into_inner);
                archiving.get(id).cloned()
            },
        }
    }

    /// The daemon's own folder.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Makes `~` and relative paths absolute, and takes out `.` and `..`.
    pub fn absolute(&self, asked: &str) -> String {
        self.within(Path::new("."), asked)
    }

    /// Like `absolute`, for a path that starts at `base`.
    pub fn within(&self, base: &Path, asked: &str) -> String {
        let path = match asked.strip_prefix('~') {
            Some("") => self.user_home.clone(),
            Some(rest) if rest.starts_with('/') => {
                self.user_home.join(rest.trim_start_matches('/'))
            }
            _ => std::path::absolute(base.join(asked)).unwrap_or_else(|_| asked.into()),
        };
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
}

/// The ids of projects that are new or not as before.
fn changed_projects(known: &Workspaces, next: &Workspaces) -> Vec<String> {
    let changed = next.projects.iter();
    let changed = changed.filter(|one| known.project(&one.project_id) != Some(one));
    changed.map(|one| one.project_id.clone()).collect()
}

fn placed(known: &Workspaces) -> impl Iterator<Item = &str> {
    let whole = known.workspaces.iter().filter(|workspace| {
        let project = workspace.project_id.as_deref();
        project.is_none_or(|id| known.project(id).is_some())
    });
    whole.map(|workspace| &*workspace.workspace_id)
}

fn real_path(path: &str) -> String {
    let real = std::fs::canonicalize(path);
    real.map_or_else(|_| path.into(), |real| real.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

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

    #[tokio::test(flavor = "multi_thread")]
    async fn a_list_does_not_wait_for_git_and_clients_hear_what_it_says() {
        let base = TestFolder::new();
        let repo = base.0.join("repo").to_string_lossy().into_owned();
        let made = std::process::Command::new("git")
            .args(["init", "--quiet", "--initial-branch", "work", &repo])
            .status();
        assert!(made.unwrap().success());
        let id = load(&base).0.open(&repo).await.unwrap();
        let id = id.workspace.workspace_id;

        let (again, mut heard) = load(&base);
        let show = async || {
            let listed = again.list(&Filter::default()).await;
            let shown = listed.iter().map(|entry| entry.workspace.clone());
            again.look_at(shown.collect());
            listed
        };
        assert_eq!(show().await[0].git, None);
        assert_eq!(heard.recv().await, Some(Update::Workspace(id.clone())));
        let git = again.find(&id).await.unwrap().git.unwrap();
        assert_eq!((git.branch.as_deref(), git.dirty), (Some("work"), false));

        std::fs::write(base.0.join("repo/new"), "").unwrap();
        show().await;
        heard.recv().await.unwrap();
        assert!(again.find(&id).await.unwrap().git.unwrap().dirty);
    }
}
