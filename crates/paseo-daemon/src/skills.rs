//! Keeps the skills for agent programs as the user wants them.

use std::sync::Arc;

use paseo_core::skills::{Selection, State, Status};
use tokio::runtime::Handle;
use tokio::sync::Mutex;

use crate::adapters::skills::{SkillError, SkillFolders};
use crate::config::{Settings, SettingsError};

/// How often a change is tried again while somebody else changes the same folders.
const TRIES: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum NotDone {
    #[error(transparent)]
    Skill(#[from] SkillError),
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error("the work on skills broke off: {0}")]
    BrokeOff(#[from] tokio::task::JoinError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub status: Status,
    pub selection: Selection,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Saved {
    /// `is_new` tells whether the settings are different now.
    Done { snapshot: Snapshot, is_new: bool },
    /// Nothing happened, because these skills would be deleted and nobody agreed to that yet.
    /// The snapshot has the old selection.
    Unconfirmed {
        snapshot: Snapshot,
        removals: Vec<String>,
    },
}

/// Does one thing after the other, so that nothing sees half of a change.
pub struct Skills {
    folders: SkillFolders,
    turn: Arc<Mutex<()>>,
}

impl Skills {
    pub fn new(folders: SkillFolders) -> Self {
        Self {
            folders,
            turn: Arc::default(),
        }
    }

    pub async fn status(&self, settings: &Arc<Settings>) -> Result<Snapshot, NotDone> {
        self.converge(settings, |_, _| Ok(())).await
    }

    /// Installs and repairs what the user wants, and deletes nothing.
    pub async fn repair(&self, settings: &Arc<Settings>) -> Result<Snapshot, NotDone> {
        let write = |folders: &SkillFolders, selection: &Selection| {
            folders.write(&folders.status(selection)?.steps)
        };
        self.converge(settings, write).await
    }

    /// The same, unless no skill is installed: a daemon that starts must not be the first to
    /// install one.
    pub async fn repair_installed(&self, settings: &Arc<Settings>) -> Result<Snapshot, NotDone> {
        let write = |folders: &SkillFolders, selection: &Selection| {
            let status = folders.status(selection)?;
            match status.state {
                State::Drift => folders.write(&status.steps),
                State::NotInstalled | State::UpToDate => Ok(()),
            }
        };
        self.converge(settings, write).await
    }

    pub async fn uninstall(&self, settings: &Arc<Settings>) -> Result<Snapshot, NotDone> {
        self.converge(settings, |folders, _| folders.remove_all())
            .await
    }

    /// Takes over what an older app had saved by itself, unless somebody chose already. Tells
    /// whether it did, and what counts now.
    pub async fn import(
        &self,
        settings: &Settings,
        selection: Selection,
    ) -> Result<(bool, Selection), NotDone> {
        let _one = self.turn.lock().await;
        if let Some(chosen) = settings.skills() {
            return Ok((false, chosen));
        }
        settings.save_skills(selection.clone()).await?;
        Ok((true, selection))
    }

    /// Changes the folders and then the settings, or nothing at all. Skills are only deleted if
    /// `confirmed` has them.
    pub async fn save(
        &self,
        settings: &Arc<Settings>,
        next: Selection,
        confirmed: Vec<String>,
    ) -> Result<Saved, NotDone> {
        let settings = Arc::clone(settings);
        self.on_disk(move |folders| save(folders, &settings, next, &confirmed))
            .await
    }

    async fn converge(
        &self,
        settings: &Arc<Settings>,
        work: impl FnOnce(&SkillFolders, &Selection) -> Result<(), SkillError> + Send + 'static,
    ) -> Result<Snapshot, NotDone> {
        let settings = Arc::clone(settings);
        self.on_disk(move |folders| {
            let selection = settings.skills().unwrap_or_default();
            folders.recover(&selection)?;
            work(folders, &selection)?;
            let status = folders.status(&selection)?;
            Ok(Snapshot { status, selection })
        })
        .await
    }

    /// Goes on to the end also if nobody waits for it any more.
    async fn on_disk<T: Send + 'static>(
        &self,
        work: impl FnOnce(&SkillFolders) -> Result<T, NotDone> + Send + 'static,
    ) -> Result<T, NotDone> {
        let turn = Arc::clone(&self.turn).lock_owned().await;
        let folders = self.folders.clone();
        let work = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            work(&folders)
        });
        work.await?
    }
}

fn save(
    folders: &SkillFolders,
    settings: &Settings,
    next: Selection,
    confirmed: &[String],
) -> Result<Saved, NotDone> {
    let previous = settings.skills().unwrap_or_default();
    folders.recover(&previous)?;
    for _ in 0..TRIES {
        let plan = folders.status(&next)?;
        let removals = plan.removals();
        if removals.iter().any(|name| !confirmed.contains(name)) {
            let status = folders.status(&previous)?;
            let selection = previous;
            return Ok(Saved::Unconfirmed {
                snapshot: Snapshot { status, selection },
                removals,
            });
        }
        // Exactly what the user agreed to happens, not what a new look would find.
        let change = folders.begin(&previous, &next, &plan.steps)?;
        let written = folders.write(&plan.steps);
        let status = match written.and_then(|()| folders.status(&next)) {
            Ok(status) => status,
            Err(error) => {
                change.roll_back()?;
                return Err(error.into());
            }
        };
        if !status.steps.is_empty() {
            // Somebody else changed the folders at the same time.
            change.roll_back()?;
            continue;
        }
        let is_new = match Handle::current().block_on(settings.save_skills(next.clone())) {
            Ok(is_new) => is_new,
            Err(error) => {
                change.roll_back()?;
                return Err(error.into());
            }
        };
        // The change is safe already. The next one drops what is left of this one.
        if let Err(error) = change.commit() {
            tracing::warn!(%error, "cannot clean up after a change of skills");
        }
        let selection = next;
        return Ok(Saved::Done {
            snapshot: Snapshot { status, selection },
            is_new,
        });
    }
    Err(SkillError::Restless.into())
}

#[cfg(test)]
mod tests;
