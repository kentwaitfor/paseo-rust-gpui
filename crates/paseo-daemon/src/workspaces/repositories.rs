//! What Git says about the folders of workspaces.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard, PoisonError};
use std::time::Duration;

use paseo_core::git::Lines;
use paseo_core::workspaces::{Checkout, Managed, Workspace, WorkspaceKind};
use tokio::time::Instant;
use uuid::Uuid;

use super::{Directory, real_path};
use crate::adapters::git;
use crate::updates::{Update, Updates};

/// How long somebody looks at a folder after they did something there.
const A_LOOK: Duration = Duration::from_secs(5 * 60);

/// Who looks at a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Looker {
    /// The daemon did something there by itself.
    Daemon,
    /// The user of this connection.
    Client(Uuid),
}

/// What repositories looked like when they were last read, by the folder of their workspaces.
pub(super) struct Repositories {
    seen: StdMutex<HashMap<String, Seen>>,
    turns: AtomicU64,
    /// Until when somebody looks at these folders.
    looks: StdMutex<HashMap<(Looker, String), Instant>>,
    /// How many things that somebody follows are in these folders.
    followed: Arc<StdMutex<HashMap<(Looker, String), usize>>>,
    pub(super) updates: Arc<Updates>,
}

/// Somebody looks at a folder until this is dropped.
pub struct Looking {
    at: (Looker, String),
    followed: Arc<StdMutex<HashMap<(Looker, String), usize>>>,
    updates: Arc<Updates>,
}

impl Drop for Looking {
    fn drop(&mut self) {
        let mut followed = locked(&self.followed);
        if let Some(count) = followed.get_mut(&self.at) {
            *count -= 1;
        }
        followed.retain(|_, count| *count > 0);
        drop(followed);
        self.updates.looks.notify_one();
    }
}

struct Seen {
    /// When the reading began. One that began earlier can end later, and has old news.
    turn: u64,
    state: git::Report,
    lines: Option<Lines>,
}

impl Repositories {
    pub(super) fn new(updates: Arc<Updates>) -> Self {
        Self {
            seen: StdMutex::default(),
            turns: AtomicU64::default(),
            looks: StdMutex::default(),
            followed: Arc::default(),
            updates,
        }
    }

    /// Reads the repository of these workspaces in one folder, and tells clients if it is not as
    /// before.
    pub(super) async fn read(&self, folder: &str, workspaces: &[String], all: &Path) -> Reading {
        let turn = self.turns.fetch_add(1, Ordering::Relaxed);
        let Ok(Some(state)) = git::report(folder, all).await else {
            return Reading::Failed;
        };
        let lines = git::changed_lines(folder, &state).await;
        {
            let mut seen = locked(&self.seen);
            let is_same = |before: &Seen| before.state == state && before.lines == lines;
            let before = seen.get(folder);
            if before.is_some_and(|before| before.turn > turn || is_same(before)) {
                return Reading::Same;
            }
            seen.insert(folder.to_owned(), Seen { turn, state, lines });
        }
        self.updates.publish(Update::Checkout(folder.to_owned()));
        for id in workspaces {
            self.updates.publish(Update::Workspace(id.clone()));
        }
        Reading::New
    }

    /// The repository of a workspace, and how many lines were changed there.
    pub(super) fn of(&self, workspace: &Workspace) -> (Option<git::Report>, Option<Lines>) {
        if workspace.kind == WorkspaceKind::Directory {
            return (None, None);
        }
        let seen = locked(&self.seen);
        let seen = seen.get(&workspace.cwd);
        let state = seen.map(|seen| seen.state.clone());
        (state, seen.and_then(|seen| seen.lines))
    }

    /// There is no repository any more.
    pub(super) fn forget(&self, folder: &str) {
        locked(&self.seen).remove(folder);
        self.updates.publish(Update::Checkout(folder.to_owned()));
    }

    fn state(&self, folder: &str) -> Option<git::Report> {
        Some(locked(&self.seen).get(folder)?.state.clone())
    }
}

/// What came out of reading a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    New,
    Same,
    Failed,
}

fn locked<T>(map: &StdMutex<T>) -> MutexGuard<'_, T> {
    // Every change is a single step, so the maps are whole after a panic.
    map.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Directory {
    /// Somebody looks at this folder, so its repository is watched for a while.
    pub fn look(&self, path: &str, by: Looker) {
        let until = Instant::now() + A_LOOK;
        locked(&self.repositories.looks).insert((by, self.absolute(path)), until);
        self.repositories.updates.looks.notify_one();
    }

    /// Somebody follows something in this folder.
    pub fn keep_looking(&self, path: &str, by: Looker) -> Looking {
        let at = (by, self.absolute(path));
        let Repositories {
            followed, updates, ..
        } = &self.repositories;
        *locked(followed).entry(at.clone()).or_default() += 1;
        updates.looks.notify_one();
        Looking {
            at,
            followed: Arc::clone(followed),
            updates: Arc::clone(updates),
        }
    }

    /// The folders that somebody looks at, and until when at least.
    pub fn looks(&self) -> HashMap<String, Instant> {
        let mut looks = locked(&self.repositories.looks);
        let now = Instant::now();
        looks.retain(|_, until| *until > now);
        let followed = locked(&self.repositories.followed);
        let followed = followed.keys().map(|at| (at, now + A_LOOK));
        let mut all = HashMap::new();
        for ((_, folder), until) in looks.iter().map(|(at, until)| (at, *until)).chain(followed) {
            let last = all.entry(folder.clone()).or_insert(until);
            *last = until.max(*last);
        }
        all
    }

    /// The folders that only this one looks at.
    pub fn looks_of(&self, by: Looker) -> HashSet<String> {
        let now = Instant::now();
        let looks = locked(&self.repositories.looks);
        let looks = looks.iter().filter(|(_, until)| **until > now);
        let followed = locked(&self.repositories.followed);
        let all = looks.map(|(at, _)| at).chain(followed.keys());
        let own = all.filter(|(who, _)| *who == by);
        own.map(|(_, folder)| folder.clone()).collect()
    }

    /// What Git said about a folder when it was last read.
    pub fn state_of(&self, folder: &str) -> Option<git::Report> {
        self.repositories.state(folder)
    }

    /// Forgets what repositories looked like, except in these folders.
    pub fn forget_others(&self, folders: &HashSet<&str>) {
        locked(&self.repositories.seen).retain(|folder, _| folders.contains(folder.as_str()));
    }

    /// What Git says about a folder. One that Paseo made is only in a repository of its own, not
    /// in one around the data folder.
    pub(super) async fn checkout(&self, path: &str) -> Result<Checkout, git::UnreadNote> {
        if !self.has_repository(path) {
            return Ok(Checkout::None);
        }
        let mut checkout = git::checkout(path, &self.worktrees).await?;
        // What is in a folder that Paseo made for a workspace goes only with that folder.
        if let Checkout::Git { ours, .. } = &mut checkout
            && self.managed(path, &real_path(path)) != Managed::Outside
        {
            *ours = None;
        }
        Ok(checkout)
    }

    /// Reads the repository of a folder again, after something was done to it. Clients hear of what
    /// is new.
    pub async fn read_again(&self, path: &str) {
        let folder = self.absolute(path);
        self.look(path, Looker::Daemon);
        self.fetch_may_work(&folder);
        self.read_folder(&folder).await;
    }

    /// The same after an agent did something. That is no reason to watch the folder.
    pub async fn read_after_command(&self, folder: &str) {
        self.fetch_may_work(folder);
        self.read_folder(folder).await;
    }

    /// What is known about a repository may be wrong. It is read when somebody needs it.
    pub fn forget_state(&self, folder: &str) {
        self.repositories.forget(folder);
    }

    /// Reads the repository of the workspaces in this folder.
    pub async fn read_folder(&self, path: &str) -> Reading {
        let known = self.known.lock().await;
        let there = known.listed(true).into_iter();
        let there = there.filter(|one| one.cwd == path && one.kind != WorkspaceKind::Directory);
        let there: Vec<String> = there.map(|one| one.workspace_id.clone()).collect();
        drop(known);
        match there.is_empty() {
            true => Reading::Same,
            false => self.repositories.read(path, &there, &self.worktrees).await,
        }
    }

    /// The state of the repository around a folder. `None` if there is none.
    pub async fn repository(&self, path: &str) -> Result<Option<git::Report>, git::Unreadable> {
        match self.has_repository(path) {
            true => git::report(path, &self.worktrees).await,
            false => Ok(None),
        }
    }

    /// Whether Paseo made a folder and it has no repository of its own.
    pub fn is_apart(&self, path: &str) -> bool {
        !self.has_repository(path)
    }

    /// Whether Git may look for a repository around a folder.
    pub(super) fn has_repository(&self, path: &str) -> bool {
        let mut within = Path::new(path)
            .ancestors()
            .take_while(|folder| !self.is_managed(folder));
        self.managed(path, &real_path(path)) == Managed::Outside
            || within.any(|folder| folder.join(".git").exists())
    }
}
