//! The pictures of projects, as clients see them.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use paseo_core::icons::{self, Icon, IconError};
use paseo_core::workspaces::Project;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::adapters::folder::is_secret;
use crate::adapters::icons::{Chosen, find, from_base64};
use crate::agents::{now, text_digest};
use crate::workspaces::Directory;

/// How long to use what was found in a project's folder.
const FRESH: Duration = Duration::from_secs(5 * 60);

/// A picture, or that there is none, with a name that changes with it.
#[derive(Debug, PartialEq, Eq)]
pub struct Shown {
    pub picture: Option<Picture>,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub mime: &'static str,
    /// In base64.
    pub data: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ChooseError {
    #[error("Project not found")]
    Missing,
    #[error("{0}")]
    Icon(#[from] IconError),
    #[error("{0}")]
    Storage(#[from] io::Error),
}

/// Where a picture is from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    /// The user chose it.
    Chosen { revision: String },
    /// It is in the folder of the project. The owner may see more than others.
    Found { folder: String, owner: bool },
}

struct Kept {
    source: Source,
    since: Instant,
    shown: Arc<Shown>,
}

impl Kept {
    fn is_fresh(&self) -> bool {
        matches!(self.source, Source::Chosen { .. }) || self.since.elapsed() < FRESH
    }
}

pub struct Icons {
    home: PathBuf,
    chosen: Arc<Chosen>,
    /// By project. Each has a lock of its own, so that only one looks and only one changes it.
    kept: StdMutex<HashMap<String, Arc<Mutex<Vec<Kept>>>>>,
}

impl Icons {
    pub fn new(home: &Path) -> Self {
        Self {
            home: home.into(),
            chosen: Arc::new(Chosen::new(home)),
            kept: StdMutex::default(),
        }
    }

    fn kept(&self, project: &str) -> Arc<Mutex<Vec<Kept>>> {
        // Every change to the list is a single step, so it is whole after a panic.
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(kept.entry(project.into()).or_default())
    }

    /// The picture of a project. `owner` says whether the client may see the daemon's own files.
    pub async fn of(&self, project: &Project, owner: bool) -> Arc<Shown> {
        let source = match &project.custom_icon_revision {
            Some(revision) => Source::Chosen {
                revision: revision.clone(),
            },
            None => Source::Found {
                folder: project.root_path.clone(),
                owner,
            },
        };
        let kept = self.kept(&project.project_id);
        let mut kept = kept.lock().await;
        kept.retain(Kept::is_fresh);
        if let Some(known) = kept.iter().find(|one| one.source == source) {
            return Arc::clone(&known.shown);
        }
        let (shown, lasts) = match &source {
            Source::Chosen { revision } => self.read(&project.project_id, revision).await,
            Source::Found { folder, owner } => {
                let icon = self.find(folder.into(), *owner).await;
                (shown("automatic", icon, "v1"), true)
            }
        };
        let shown = Arc::new(shown);
        // A project has either a chosen picture or one from the folder where it is now.
        kept.retain(|one| match (&one.source, &source) {
            (Source::Found { folder: a, .. }, Source::Found { folder: b, .. }) => a == b,
            _ => false,
        });
        if lasts {
            kept.push(Kept {
                source,
                since: Instant::now(),
                shown: Arc::clone(&shown),
            });
        }
        shown
    }

    /// The picture in any folder.
    pub async fn find(&self, folder: PathBuf, owner: bool) -> Option<Icon> {
        let home = self.home.clone();
        aside(move || Ok(find(&folder, &|path| is_secret(&home, path, owner))))
            .await
            .ok()?
    }

    /// Also says whether it is worth keeping. After a passing error it is not.
    async fn read(&self, project: &str, revision: &str) -> (Shown, bool) {
        let (chosen, project) = (Arc::clone(&self.chosen), project.to_owned());
        let read = aside(move || chosen.read(&project)).await;
        let lasts = match &read {
            Ok(_) => true,
            Err(error) => error.kind() == io::ErrorKind::NotFound,
        };
        let icon = read.ok().and_then(|bytes| icons::chosen(bytes).ok());
        (shown("custom", icon, revision), lasts)
    }

    /// Sets a picture in base64, or goes back to the one in the folder.
    pub async fn choose(
        &self,
        workspaces: &Directory,
        project: &str,
        data: Option<&str>,
    ) -> Result<(), ChooseError> {
        let kept = self.kept(project);
        let mut kept = kept.lock().await;
        let known = workspaces.project_or_archived(project).await;
        if known.is_none() {
            self.forget(project);
            return Err(ChooseError::Missing);
        }
        let icon = data.map(|data| icons::chosen(from_base64(data)));
        let icon = icon.transpose()?;
        kept.clear();
        let (chosen, id) = (Arc::clone(&self.chosen), project.to_owned());
        let revision = icon.is_some().then(|| Uuid::new_v4().to_string());
        aside(move || match icon {
            Some(icon) => chosen.write(&id, &icon),
            None => chosen.remove(&id),
        })
        .await?;
        let set = |project: &mut Project| project.custom_icon_revision = revision;
        if !workspaces.change_project(project, &now(), set).await? {
            // It was removed in the meantime.
            self.remove(project).await;
            return Err(ChooseError::Missing);
        }
        Ok(())
    }

    /// Forgets a project that was removed.
    pub async fn remove(&self, project: &str) {
        self.forget(project);
        let (chosen, id) = (Arc::clone(&self.chosen), project.to_owned());
        if let Err(error) = aside(move || chosen.remove(&id)).await {
            tracing::warn!(%error, project, "the picture of a removed project is still there");
        }
    }

    fn forget(&self, project: &str) {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.remove(project);
    }
}

fn shown(source: &str, icon: Option<Icon>, none: &str) -> Shown {
    let picture = icon.map(|icon| Picture {
        mime: icon.mime,
        data: BASE64_STANDARD.encode(icon.bytes),
    });
    let revision = match &picture {
        None => format!("{source}:none:{none}"),
        Some(Picture { mime, data }) => {
            format!("{source}:{}", text_digest(&format!("{mime}\0{data}")))
        }
    };
    Shown { picture, revision }
}

/// Runs work that waits for the disk.
async fn aside<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    let work = tokio::task::spawn_blocking(work).await;
    work.unwrap_or_else(|error| Err(io::Error::other(error)))
}
