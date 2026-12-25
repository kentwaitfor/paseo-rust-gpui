//! Archives workspaces whose folders somebody deleted.

use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream;
use paseo_core::workspaces::{Managed, Workspace};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use super::{Directory, real_path};
use crate::updates::Update;

/// Folders that are looked at together. Each one keeps its place until the system answers, so that a disk that
/// hangs never costs more threads than this.
const LOOKS: usize = 2;
/// How long the system may take for a folder.
const PATIENCE: Duration = Duration::from_secs(5);

/// What is at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Seen {
    Folder,
    /// There is nothing, or something that is no folder.
    Nothing,
    /// The system did not say.
    Unclear,
}

impl Seen {
    fn of(found: io::Result<std::fs::Metadata>) -> Self {
        match found {
            Ok(found) if found.is_dir() => Self::Folder,
            Ok(_) => Self::Nothing,
            Err(error) => match error.kind() {
                ErrorKind::NotFound | ErrorKind::NotADirectory => Self::Nothing,
                _ => Self::Unclear,
            },
        }
    }
}

/// Looks at folders without waiting for a disk that does not answer.
pub(super) struct Looks(Arc<Semaphore>);

impl Default for Looks {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(LOOKS)))
    }
}

impl Looks {
    async fn at(&self, folders: impl IntoIterator<Item = String>) -> HashMap<String, Seen> {
        let silent = AtomicUsize::new(0);
        let look = async |folder: String| {
            // All places can be taken by now, so nobody would answer.
            let seen = match silent.load(Ordering::Relaxed) < LOOKS {
                true => timeout(PATIENCE, self.look(&folder)).await,
                false => Ok(Seen::Unclear),
            };
            let seen = seen.unwrap_or_else(|_| {
                silent.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(folder, "the system does not say whether a folder is there");
                Seen::Unclear
            });
            (folder, seen)
        };
        let looks = stream::iter(folders).map(look);
        looks.buffer_unordered(LOOKS).collect().await
    }

    async fn look(&self, folder: &str) -> Seen {
        let Ok(place) = Arc::clone(&self.0).acquire_owned().await else {
            return Seen::Unclear;
        };
        let folder = folder.to_owned();
        let look = tokio::task::spawn_blocking(move || {
            let _place = place;
            Seen::of(std::fs::metadata(folder))
        });
        look.await.unwrap_or(Seen::Unclear)
    }
}

impl Directory {
    /// Archives the workspaces whose folders are gone, and tells `archived` their ids. Nothing is deleted, and
    /// their agents stay. Returns what is at the folders of all the others and of the projects.
    pub(super) async fn archive_missing(&self, archived: impl Fn(&str)) -> HashMap<String, Seen> {
        let known = self.known.lock().await;
        let active = known.workspaces.iter();
        let active = active.filter(|one| one.archived_at.is_none());
        let folders: HashSet<String> = active.map(|one| one.cwd.clone()).collect();
        drop(known);
        let mut seen = self.looks.at(folders).await;

        // Only after that. If a disk goes away in between, its workspaces stay.
        let is_gone = |folder: &str| seen.get(folder) == Some(&Seen::Nothing);
        let known = self.known.lock().await;
        let projects = known.projects.iter();
        let projects = projects.filter(|one| one.archived_at.is_none());
        let projects = projects.map(|one| one.root_path.clone());
        let alone = known.workspaces.iter();
        let alone = alone.filter(|one| one.project_id.is_none() && is_gone(&one.cwd));
        let places = projects.chain(alone.filter_map(|one| self.place_of(one)));
        let places: HashSet<String> = places.collect();
        drop(known);
        let places = self.looks.at(places).await;

        let is_there = |folder: &str| places.get(folder) == Some(&Seen::Folder);
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let now = format!("{:.3}", jiff::Timestamp::now());
        let missing = next.archive_missing(&now, is_gone, is_there, |one| self.place_of(one));
        if !missing.is_empty() {
            if let Err(error) = self.save(&mut known, next) {
                tracing::warn!(%error, "cannot archive workspaces whose folders are gone");
                return places;
            }
            drop(known);
            for id in &missing {
                tracing::info!(id, "archived a workspace, because its folder is gone");
                self.setups.forget(id);
                archived(id);
                self.publish(Update::Workspace(id.clone()));
            }
        }
        seen.extend(places);
        seen
    }

    /// The folder that has to be there if one without a project is only gone because somebody deleted it.
    /// `None` if Paseo did not make it.
    fn place_of(&self, workspace: &Workspace) -> Option<String> {
        let folder = &workspace.cwd;
        let place = match self.managed(folder, &real_path(folder)) {
            Managed::Outside if workspace.is_paseo_owned_directory => {
                Path::new(folder).parent()?.parent()?
            }
            Managed::Outside => return None,
            Managed::Made | Managed::Below => &self.home,
        };
        Some(place.to_string_lossy().into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    #[tokio::test(flavor = "multi_thread")]
    async fn says_what_is_at_a_path() {
        let base = TestFolder::new();
        std::fs::write(base.0.join("file"), "").unwrap();
        std::os::unix::fs::symlink("nowhere", base.0.join("link")).unwrap();
        std::os::unix::fs::symlink("circle", base.0.join("circle")).unwrap();
        let path = |name: &str| base.0.join(name).to_string_lossy().into_owned();
        let expected = [
            ("", Seen::Folder),
            ("file", Seen::Nothing),
            ("file/below", Seen::Nothing),
            ("link", Seen::Nothing),
            ("circle", Seen::Unclear),
        ];
        let folders = expected.map(|(name, _)| path(name));
        let seen = Looks::default().at(folders).await;
        assert_eq!(
            seen,
            HashMap::from(expected.map(|(name, seen)| (path(name), seen)))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_disk_that_does_not_answer_is_not_waited_for_long() {
        let looks = Looks::default();
        let _stuck = Arc::clone(&looks.0).acquire_many_owned(2).await.unwrap();
        let began = tokio::time::Instant::now();
        let seen = looks.at((0..100).map(|n| format!("/{n}"))).await;
        assert!(seen.values().all(|seen| *seen == Seen::Unclear));
        assert_eq!((seen.len(), began.elapsed()), (100, PATIENCE));
    }
}
