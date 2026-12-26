//! Opens, changes and puts away workspaces and projects.

use std::io;
use std::path::Path;
use std::sync::PoisonError;

use indexmap::IndexMap;
use paseo_core::workspaces::{
    Checkout, CreateError, Folder, Managed, Resident, Surroundings, Wishes, Workspace,
    WorkspaceKind, Workspaces,
};

use super::{Directory, Entry, OpenError, real_path};
use crate::adapters::git;
use crate::updates::Update;

impl Directory {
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
            self.announced(wishes, |wishes| known.create(folder, around, wishes))
        })
        .await
    }

    /// The same, but in the project of the workspace that the folder has already.
    pub async fn create_beside(&self, asked: &str, wishes: Wishes) -> Result<Entry, OpenError> {
        self.change(asked, |known, folder, around| {
            self.announced(wishes, |wishes| known.create_beside(folder, around, wishes))
        })
        .await
    }

    /// Like [`Self::create`] for a new agent, also if the folder is missing. The agent cannot start there then,
    /// but its workspace stays, as in Paseo.
    pub async fn create_for_agent(&self, asked: &str, wishes: Wishes) -> Result<Entry, OpenError> {
        let path = self.absolute(asked);
        self.change_at(path, |known, folder, around| {
            self.announced(wishes, |wishes| known.create(folder, around, wishes))
        })
        .await
    }

    /// Makes a workspace, and tells clients that its first agent is about to start if that is so.
    pub(super) fn announced(
        &self,
        wishes: Wishes,
        make: impl FnOnce(Wishes) -> Result<String, CreateError>,
    ) -> Result<String, OpenError> {
        let expects_agent = wishes.expects_agent;
        let id = make(wishes)?;
        if expects_agent {
            self.publish(Update::Expects(id.clone()));
        }
        Ok(id)
    }

    /// Like [`Self::create_for_agent`], but a worktree that Paseo made stays in the project of its repository.
    pub async fn create_for_schedule(
        &self,
        asked: &str,
        wishes: Wishes,
    ) -> Result<Entry, OpenError> {
        let path = self.absolute(asked);
        let checkout = self.checkout(&path).await?;
        let Some(main) = self.repository_of_ours(&path, &checkout) else {
            return self.create_for_agent(asked, wishes).await;
        };
        let real = real_path(&path);
        self.change_at(main, |known, repository, around| {
            let folder = Folder {
                path: &path,
                real_path: &real,
                checkout: &checkout,
                managed: self.managed(&path, &real),
            };
            Ok(known.create_in_known_worktree(&folder, repository, around, wishes)?)
        })
        .await
    }

    /// The first folder of the repository, if this is a worktree that Paseo made.
    fn repository_of_ours(&self, path: &str, checkout: &Checkout) -> Option<String> {
        let Checkout::Git {
            root,
            main_root,
            ours: Some(_),
            ..
        } = checkout
        else {
            return None;
        };
        let is_outside = self.managed(path, &real_path(path)) == Managed::Outside;
        is_outside.then(|| main_root.as_ref().unwrap_or(root).clone())
    }

    /// Looks at a folder, changes what is known, and saves it.
    pub(super) async fn change(
        &self,
        asked: &str,
        change: impl FnOnce(&mut Workspaces, &Folder, &Surroundings) -> Result<String, OpenError>,
    ) -> Result<Entry, OpenError> {
        let path = self.existing(asked).await?;
        self.change_at(path, change).await
    }

    /// The full path of a folder that has to be there.
    pub(super) async fn existing(&self, asked: &str) -> Result<String, OpenError> {
        let given = self.without_tilde(asked);
        let found = tokio::fs::metadata(&given).await;
        match found.is_ok_and(|found| found.is_dir()) {
            true => Ok(self.absolute(asked)),
            // Clients see the path as it was given.
            false => Err(OpenError::NotFound(given.to_string_lossy().into_owned())),
        }
    }

    /// The same for a folder that may be missing.
    pub(super) async fn change_at(
        &self,
        path: String,
        change: impl FnOnce(&mut Workspaces, &Folder, &Surroundings) -> Result<String, OpenError>,
    ) -> Result<Entry, OpenError> {
        let checkout = self.checkout(&path).await?;
        let real = real_path(&path);
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let id = change(
            &mut next,
            &Folder {
                path: &path,
                real_path: &real,
                checkout: &checkout,
                managed: self.managed(&path, &real),
            },
            &Surroundings {
                now: &format!("{:.3}", jiff::Timestamp::now()),
                ..self.around()
            },
        )?;
        let projects = changed_projects(&known, &next);
        let mut before = known.workspaces.iter();
        let before = before.find(|one| one.workspace_id == id);
        let since = before.and_then(|one| one.archived_at.clone());
        self.save(&mut known, next)?;
        let entry = self.entry(&known, &id).ok_or(OpenError::NotFound(path))?;
        let updates = &self.repositories.updates;
        let back_since = since.filter(|_| entry.workspace.archived_at.is_none());
        if back_since.is_some() {
            // Its agents come first. Then `is_back` tells the rest.
            updates.publish(Update::Returns(id.clone()));
        }
        drop(known);
        self.read_again(&entry.workspace.cwd).await;
        for project in projects {
            updates.publish(Update::Project(project));
        }
        updates.publish(Update::Workspace(id));
        // Of what Git said before, the answer has only the changed lines, like Paseo's. Lists and updates have the rest.
        Ok(Entry {
            git: None,
            back_since,
            ..entry
        })
    }

    /// Saves what is known if it changed. The lock is held meanwhile, so that saves cannot overtake
    /// each other.
    pub(super) fn save(&self, known: &mut Workspaces, next: Workspaces) -> io::Result<()> {
        if next != *known {
            tokio::task::block_in_place(|| self.registry.save(&next))?;
            *known = next;
        }
        Ok(())
    }

    /// Gives a workspace a title of its own, or takes that away. `false` if there is no such
    /// workspace.
    pub async fn rename(&self, id: &str, title: Option<String>, at: &str) -> io::Result<bool> {
        let renamed = self.edit(id, at, |workspace| workspace.title = title);
        Ok(renamed.await?.is_some())
    }

    /// Changes what users chose for a workspace. Returns what came out, or `None` if there is no
    /// such workspace.
    pub async fn edit<T>(
        &self,
        id: &str,
        at: &str,
        change: impl FnOnce(&mut Workspace) -> T,
    ) -> io::Result<Option<T>> {
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let mut workspaces = next.workspaces.iter_mut();
        let Some(workspace) = workspaces.find(|one| one.workspace_id == id) else {
            return Ok(None);
        };
        let result = change(workspace);
        workspace.updated_at = at.into();
        self.save(&mut known, next)?;
        drop(known);
        self.publish(Update::Workspace(id.into()));
        Ok(Some(result))
    }

    /// Gives a workspace a better title than the start of its first message, which is `first`. A title that
    /// the user chose stays. `branch` is the new name of its branch, if that got one too.
    pub async fn name_better(
        &self,
        id: &str,
        title: String,
        branch: Option<String>,
        first: Option<&str>,
        at: &str,
    ) -> io::Result<()> {
        let can_change = |workspace: &Workspace| {
            let now = workspace.title.as_deref().filter(|now| !now.is_empty());
            now.is_none_or(|now| Some(now) == first)
        };
        let found = self.find(id).await;
        let is_better = found.is_some_and(|entry| can_change(&entry.workspace));
        if !is_better && branch.is_none() {
            return Ok(());
        }
        let better = |workspace: &mut Workspace| {
            if can_change(workspace) {
                workspace.title = Some(title);
            }
            workspace.branch = branch.or(workspace.branch.take());
        };
        self.edit(id, at, better).await.map(drop)
    }

    /// Puts a workspace away. Its folder stays as it is. `merged` is the address of the pull request, if this happens
    /// because it was merged.
    pub async fn archive(&self, id: &str, at: &str, merged: Option<&str>) -> io::Result<()> {
        let found = self.find(id).await.map(|entry| entry.workspace);
        let head = match found.filter(|found| found.kind == WorkspaceKind::Worktree) {
            Some(found) => git::head(found.worktree_root.as_ref().unwrap_or(&found.cwd)).await,
            None => None,
        };
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        if next.archive(id, at, head) {
            if let Some(url) = merged {
                next.note_merge(id, url);
            }
            self.save(&mut known, next)?;
            self.setups.forget(id);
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

    /// Remembers that the pull request at `url` was merged, so that it does not archive the workspace again.
    pub async fn note_merge(&self, id: &str, url: &str) -> io::Result<()> {
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        match next.note_merge(id, url) {
            true => self.save(&mut known, next),
            false => Ok(()),
        }
    }

    /// Clients hear nothing of a workspace from now on, because its agents come back first.
    pub fn returns(&self, id: &str) {
        self.publish(Update::Returns(id.to_owned()));
    }

    /// The agents of a workspace that came back are back too.
    pub fn is_back(&self, id: &str) {
        self.publish(Update::Returned(id.to_owned()));
        self.publish(Update::Workspace(id.to_owned()));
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

    /// Forgets a project. `workspaces` were in it, and clients hear that they are gone with it.
    pub async fn remove_project(&self, id: &str, workspaces: Vec<String>) -> io::Result<()> {
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        next.remove_project(id);
        let was_known = next != *known;
        self.save(&mut known, next)?;
        for id in &workspaces {
            self.setups.forget(id);
        }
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

    /// Makes workspaces and projects for the folders of agents, if the files with those are not
    /// there yet. Folders that are gone get none.
    pub async fn make_first(&self, residents: &[Resident]) -> Result<(), OpenError> {
        if self.registry.is_complete() {
            return Ok(());
        }
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        // From when to when agents worked in each folder.
        let mut folders: IndexMap<String, (&Resident, &str, &str)> = IndexMap::new();
        for one in residents {
            let real = real_path(&one.cwd);
            if !known.wants_place(one)
                || self.managed(&one.cwd, &real) != Managed::Outside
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
                checkout: &git::checkout(&one.cwd, &self.worktrees).await?,
                managed: Managed::Outside,
            };
            next.place(&folder, since, until, &self.around());
        }
        self.save(&mut known, next)?;
        Ok(())
    }

    pub(super) fn publish(&self, update: Update) {
        self.repositories.updates.publish(update);
    }

    pub(super) fn around(&self) -> Surroundings<'_> {
        Surroundings {
            server_id: &self.server_id,
            now: "",
            random_id: &|| format!("{:016x}", rand::random::<u64>()),
        }
    }
}

/// The ids of projects that are new or not as before.
pub(super) fn changed_projects(known: &Workspaces, next: &Workspaces) -> Vec<String> {
    let changed = next.projects.iter();
    let changed = changed.filter(|one| known.project(&one.project_id) != Some(one));
    changed.map(|one| one.project_id.clone()).collect()
}
