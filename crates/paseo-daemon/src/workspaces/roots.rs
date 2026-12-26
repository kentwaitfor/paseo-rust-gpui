//! Keeps projects and workspaces in step with the repositories in their folders, which can come and
//! go at any time.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream;
use paseo_core::workspaces::{Checkout, Folder, ProjectKind, Surroundings, WorkspaceKind};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep, sleep_until};

use super::changes::changed_projects;
use super::missing::Seen;
use super::{Directory, real_path};
use crate::adapters::git::{Arrivals, Mark};
use crate::updates::Update;

/// Changes that come this close together are looked at together.
const TOGETHER: Duration = Duration::from_millis(100);
/// How often everything is read again, for what nobody was told of.
const AGAIN: Duration = Duration::from_secs(5 * 60);
/// How often and how soon to try again while Git finds nothing in a `.git`. It may still be made.
const TRIES: (usize, Duration) = (5, Duration::from_millis(500));
/// Folders that are read at the same time.
const READS: usize = 4;

impl Directory {
    /// Runs until the daemon ends. `archived` hears which workspaces are archived because their folders are gone.
    pub async fn follow_repositories(&self, archived: impl Fn(&str)) {
        let told = Arc::new(Notify::new());
        let news = Arc::clone(&told);
        self.repositories.updates.listen(move |update| {
            if matches!(
                **update,
                Update::Project(_) | Update::Workspace(_) | Update::ProjectRemoved { .. }
            ) {
                news.notify_one();
            }
            true
        });
        let mut arrivals = Some(Arrivals::new(Arc::clone(&told)));
        let mut marks: HashMap<String, Mark> = HashMap::new();
        let mut read_all_at = Instant::now();
        // Folders to look at again, and how often that was done.
        let mut unsure = (vec![], 0);
        loop {
            let roots = self.roots().await;
            // It gets lost only if the system made it panic. Then the clock is left.
            if let Some(mut watched) = arrivals.take() {
                let folders: HashSet<PathBuf> = roots.keys().map(PathBuf::from).collect();
                let watch = tokio::task::spawn_blocking(move || {
                    watched.watch(&folders);
                    watched
                });
                arrivals = watch.await.ok();
            }
            // Only now, so that nothing is missed in between.
            let mut changed = changed(&mut marks, &roots);
            if changed.is_empty() {
                changed = std::mem::take(&mut unsure.0);
                unsure.1 += 1;
            } else {
                changed.append(&mut unsure.0);
                unsure.1 = 0;
            }
            if read_all_at <= Instant::now() {
                let seen = self.archive_missing(&archived).await;
                let is_there =
                    |folder: &Path| seen.get(&*folder.to_string_lossy()) == Some(&Seen::Folder);
                self.take_over(is_there).await;
                read_all_at = Instant::now() + AGAIN;
            } else if !changed.is_empty() {
                let is_there = |folder: &Path| changed.iter().any(|root| folder.starts_with(root));
                unsure.0 = self.take_over(is_there).await;
            }
            if unsure.1 >= TRIES.0 {
                unsure.0.clear();
            }
            let again_at = match unsure.0.is_empty() {
                true => read_all_at,
                false => Instant::now() + TRIES.1,
            };
            tokio::select! {
                () = told.notified() => sleep(TOGETHER).await,
                () = sleep_until(again_at) => {}
            }
        }
    }

    /// The folders in which a repository can come up, and whether there was one when they were last
    /// read. Workspaces of a project are in its folder, or in a repository already.
    async fn roots(&self) -> HashMap<String, bool> {
        let known = self.known.lock().await;
        let projects = known.projects.iter();
        let projects = projects.filter(|one| one.archived_at.is_none());
        let projects = projects.map(|one| (one.root_path.clone(), one.kind == ProjectKind::Git));
        let alone = known.workspaces.iter();
        let alone = alone.filter(|one| one.project_id.is_none() && one.archived_at.is_none());
        let alone = alone.map(|one| (one.cwd.clone(), one.kind != WorkspaceKind::Directory));
        projects.chain(alone).collect()
    }

    /// Reads the repositories of all projects and workspaces in some folders. Clients hear of what
    /// is new. Returns the folders in which Git finds nothing although there is something.
    async fn take_over(&self, is_wanted: impl Fn(&Path) -> bool) -> Vec<String> {
        let known = self.known.lock().await;
        let active = known.projects.iter();
        let active = active.filter(|one| one.archived_at.is_none());
        let projects = active.map(|one| one.root_path.clone());
        let active = known.workspaces.iter();
        let active = active.filter(|one| one.archived_at.is_none());
        let folders: HashSet<String> = projects.chain(active.map(|one| one.cwd.clone())).collect();
        drop(known);
        let folders = folders.into_iter();
        let folders = folders.filter(|folder| is_wanted(Path::new(folder)));
        let mut read = stream::iter(folders)
            .map(|folder| async move {
                let about = tokio::fs::metadata(&folder).await;
                let is_there = about.is_ok_and(|about| about.is_dir());
                let checkout = match is_there {
                    // What is known about a worktree with a damaged note stays.
                    true => self.checkout(&folder).await.ok(),
                    false => None,
                };
                (folder, checkout)
            })
            .buffer_unordered(READS);
        let mut unsure = vec![];
        while let Some((folder, checkout)) = read.next().await {
            // Of a folder that is gone, nobody knows anything new.
            let Some(checkout) = checkout else { continue };
            if checkout == Checkout::None && self.should_have_one(&folder) {
                unsure.push(folder);
            } else if let Err(error) = self.take_over_one(&folder, &checkout).await {
                tracing::warn!(folder, %error, "cannot save what Git says about a folder");
            }
        }
        unsure
    }

    fn should_have_one(&self, folder: &str) -> bool {
        let mut above = Path::new(folder).ancestors();
        self.has_repository(folder) && above.any(|above| above.join(".git").exists())
    }

    async fn take_over_one(&self, path: &str, checkout: &Checkout) -> std::io::Result<()> {
        let real = real_path(path);
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let folder = Folder {
            path,
            real_path: &real,
            checkout,
            managed: self.managed(path, &real),
        };
        next.take_over(
            &folder,
            &Surroundings {
                now: &format!("{:.3}", jiff::Timestamp::now()),
                ..self.around()
            },
        );
        if next == *known {
            return Ok(());
        }
        let projects = changed_projects(&known, &next);
        let both = known.workspaces.iter().zip(&next.workspaces);
        let changed = both.filter(|(before, after)| before != after);
        let (mut workspaces, mut has_other_kind) = (vec![], false);
        for (before, after) in changed {
            workspaces.push(after.workspace_id.clone());
            has_other_kind |= before.kind != after.kind;
        }
        for one in next.listed(true) {
            let project = one.project_id.as_ref();
            let is_new = !workspaces.contains(&one.workspace_id);
            if is_new && project.is_some_and(|project| projects.contains(project)) {
                workspaces.push(one.workspace_id.clone());
            }
        }
        self.save(&mut known, next)?;
        drop(known);
        for project in projects {
            self.publish(Update::Project(project));
        }
        for workspace in workspaces {
            self.publish(Update::Workspace(workspace));
        }
        match checkout {
            Checkout::None if has_other_kind => self.repositories.forget(path),
            Checkout::Git { .. } if has_other_kind => {
                self.read_folder(path).await;
            }
            _ => {}
        }
        Ok(())
    }
}

/// The folders in which a repository came or went. One that is new here counts if nobody knew of its
/// repository.
fn changed(marks: &mut HashMap<String, Mark>, roots: &HashMap<String, bool>) -> Vec<String> {
    marks.retain(|folder, _| roots.contains_key(folder));
    let mut changed = vec![];
    for (folder, had_one) in roots {
        // Nobody knows what is there now.
        let Ok(mark) = Mark::of(Path::new(folder)) else {
            continue;
        };
        let is_news = match marks.get(folder) {
            Some(before) => *before != mark,
            None => mark.is_there() && !had_one,
        };
        if is_news {
            changed.push(folder.clone());
        }
        marks.insert(folder.clone(), mark);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::git::tests::commands;
    use crate::updates::Updates;

    const LONG: Duration = Duration::from_secs(20);

    async fn becomes(directory: &Directory, folder: &str, kinds: (ProjectKind, WorkspaceKind)) {
        let wait = async {
            loop {
                let known = directory.known.lock().await;
                let project = known.projects.iter().find(|one| one.root_path == folder);
                let workspace = known.workspaces.iter().find(|one| one.cwd == folder);
                if (project.unwrap().kind, workspace.unwrap().kind) == kinds {
                    return;
                }
                drop(known);
                sleep(Duration::from_millis(20)).await;
            }
        };
        let done = tokio::time::timeout(LONG, wait).await;
        assert!(done.is_ok(), "{folder} never was {kinds:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_repository_that_comes_or_goes_changes_the_project_and_its_workspace() {
        let base = TestFolder::new();
        let updates = Arc::new(Updates::default());
        let (sender, mut heard) = tokio::sync::mpsc::unbounded_channel();
        updates.listen(move |update| {
            if let Update::Checkout(folder) = &**update {
                let _ = sender.send(folder.clone());
            }
            true
        });
        let home = base.0.join("home");
        let directory = Directory::load(&home, "srv".into(), base.0.clone(), updates);
        let directory = Arc::new(directory.unwrap());
        let mut folders = vec![];
        for name in ["early", "late"] {
            std::fs::create_dir(base.0.join(name)).unwrap();
            let opened = directory.open(&format!("~/{name}")).await.unwrap();
            folders.push(opened.workspace.cwd);
        }
        let (early, late) = (&folders[0], &folders[1]);
        // This one came before anybody watched.
        commands(early, &["init -q -b main"]).await;
        let followed = Arc::clone(&directory);
        let follow = tokio::spawn(async move { followed.follow_repositories(|_| {}).await });
        let with = (ProjectKind::Git, WorkspaceKind::LocalCheckout);
        let without = (ProjectKind::NonGit, WorkspaceKind::Directory);
        becomes(&directory, early, with).await;
        assert_eq!(heard.recv().await.as_ref(), Some(early));

        becomes(&directory, late, without).await;
        commands(late, &["init -q -b main"]).await;
        becomes(&directory, late, with).await;
        assert_eq!(heard.recv().await.as_ref(), Some(late));
        assert!(directory.state_of(late).is_some());
        std::fs::remove_dir_all(Path::new(late).join(".git")).unwrap();
        becomes(&directory, late, without).await;
        assert_eq!(heard.recv().await.as_ref(), Some(late));
        assert!(directory.state_of(late).is_none());
        follow.abort();
    }
}
