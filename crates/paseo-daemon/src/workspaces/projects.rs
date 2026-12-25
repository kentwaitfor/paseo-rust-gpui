//! Adds projects without a workspace, and changes what users chose for them.

use std::io;
use std::path::Path;

use paseo_core::remotes::Source;
use paseo_core::workspaces::{Folder, Project, Surroundings};
use tokio::fs;

use super::{Directory, OpenError, real_path};
use crate::adapters::folder::said;
use crate::adapters::git::{self, NotCloned};
use crate::updates::Update;

/// Why there is no new folder for a project.
#[derive(Debug, thiserror::Error)]
pub enum MakeError {
    #[error("{0}")]
    Name(&'static str),
    #[error("Parent directory is required")]
    NoParent,
    #[error("Parent directory not found: {0}")]
    ParentMissing(String),
    #[error("Permission denied reading parent directory: {0}")]
    ParentLocked(String),
    #[error("Failed to inspect parent directory: {0}")]
    Parent(String),
    #[error("Directory already exists: {0}")]
    Exists(String),
    /// The parent went away in the meantime.
    #[error("Parent directory not found: {parent}")]
    ParentLeft { parent: String, path: String },
    #[error("Permission denied creating directory: {0}")]
    Locked(String),
    #[error("Failed to create directory: {error}")]
    Folder { error: String, path: String },
    #[error("Failed to register project: {error}")]
    Project { error: OpenError, path: String },
    #[error("Failed to register project and roll back directory: {error}")]
    Stuck { error: String, path: String },
}

/// Why there is no project with a clone.
#[derive(Debug, thiserror::Error)]
pub enum CloneError {
    #[error(transparent)]
    Clone(#[from] NotCloned),
    #[error(transparent)]
    Project(#[from] OpenError),
}

impl MakeError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Name(_) => "invalid_name",
            Self::NoParent | Self::ParentMissing(_) | Self::ParentLeft { .. } => {
                "parent_directory_not_found"
            }
            Self::ParentLocked(_) | Self::Locked(_) => "permission_denied",
            Self::Parent(_) | Self::Folder { .. } => "filesystem_error",
            Self::Exists(_) => "directory_exists",
            Self::Project { .. } | Self::Stuck { .. } => "registration_failed",
        }
    }

    /// The folder that was to be made, if it came so far.
    pub fn path(self) -> Option<String> {
        match self {
            Self::Exists(path)
            | Self::Locked(path)
            | Self::ParentLeft { path, .. }
            | Self::Folder { path, .. }
            | Self::Project { path, .. }
            | Self::Stuck { path, .. } => Some(path),
            Self::Name(_)
            | Self::NoParent
            | Self::ParentMissing(_)
            | Self::ParentLocked(_)
            | Self::Parent(_) => None,
        }
    }
}

impl Directory {
    /// The project of exactly this folder, or a new one, without a workspace.
    pub async fn add_project(&self, asked: &str) -> Result<Project, OpenError> {
        let path = self.existing(asked).await?;
        let real = real_path(&path);
        let checkout = self.checkout(&path).await?;
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        let folder = Folder {
            path: &path,
            real_path: &real,
            checkout: &checkout,
            managed: self.managed(&path, &real),
        };
        let around = Surroundings {
            now: &format!("{:.3}", jiff::Timestamp::now()),
            ..self.around()
        };
        let id = next.project_at(&folder, &around);
        let id = id.ok_or(OpenError::Managed)?;
        let is_news = next != *known;
        self.save(&mut known, next)?;
        let project = known.project(&id).cloned();
        drop(known);
        if is_news {
            self.publish(Update::Project(id));
        }
        project.ok_or(OpenError::NotFound(path))
    }

    /// Makes a folder and adds it as a project. The folder goes again if that fails.
    pub async fn make_project(&self, parent: &str, name: &str) -> Result<Project, MakeError> {
        check_name(name).map_err(MakeError::Name)?;
        let parent = match parent.trim() {
            "" => return Err(MakeError::NoParent),
            parent => self.absolute(parent),
        };
        match fs::metadata(&parent).await {
            Ok(found) if found.is_dir() => {}
            Ok(_) => return Err(MakeError::ParentMissing(parent)),
            Err(error) => {
                return Err(match error.kind() {
                    io::ErrorKind::PermissionDenied => MakeError::ParentLocked(parent),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
                        MakeError::ParentMissing(parent)
                    }
                    _ => MakeError::Parent(said(&error, "stat", Path::new(&parent))),
                });
            }
        }
        let path = Path::new(&parent).join(name).to_string_lossy().into_owned();
        if let Err(error) = fs::create_dir(&path).await {
            return Err(match error.kind() {
                io::ErrorKind::AlreadyExists => MakeError::Exists(path),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
                    MakeError::ParentLeft { parent, path }
                }
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                    MakeError::Locked(path)
                }
                _ => MakeError::Folder {
                    error: said(&error, "mkdir", Path::new(&path)),
                    path,
                },
            });
        }
        match self.add_project(&path).await {
            Ok(project) => Ok(project),
            Err(error) => Err(match fs::remove_dir(&path).await {
                Ok(()) => MakeError::Project { error, path },
                Err(error) => MakeError::Stuck {
                    error: said(&error, "rmdir", Path::new(&path)),
                    path,
                },
            }),
        }
    }

    /// Clones a repository into a folder in `parent`, and adds it as a project. Also returns that folder.
    pub async fn clone_project(
        &self,
        source: &Source,
        parent: &str,
    ) -> (String, Result<Project, CloneError>) {
        let root = self.within(Path::new(parent), &source.folder);
        let cloned = async {
            git::clone(source, parent, &root).await?;
            Ok(self.add_project(&root).await?)
        };
        let cloned = cloned.await;
        (root, cloned)
    }

    /// Changes what the user chose for a project. `false` if there is no such project.
    pub async fn change_project(
        &self,
        id: &str,
        at: &str,
        change: impl FnOnce(&mut Project),
    ) -> io::Result<bool> {
        let mut known = self.known.lock().await;
        let mut next = known.clone();
        if !next.change_project(id, at, change) {
            return Ok(false);
        }
        self.save(&mut known, next)?;
        let listed = known.listed(true).into_iter();
        let workspaces = listed.filter(|one| one.project_id.as_deref() == Some(id));
        let workspaces: Vec<_> = workspaces.map(|one| one.workspace_id.clone()).collect();
        drop(known);
        self.publish(Update::Project(id.into()));
        for workspace in workspaces {
            self.publish(Update::Workspace(workspace));
        }
        Ok(true)
    }
}

fn check_name(name: &str) -> Result<(), &'static str> {
    let is_drive =
        name.as_bytes().get(1) == Some(&b':') && name.as_bytes()[0].is_ascii_alphabetic();
    Err(match name {
        _ if name.trim().is_empty() => "Directory name cannot be empty",
        _ if name != name.trim() => "Directory name cannot start or end with whitespace",
        "." | ".." => "Directory name cannot be . or ..",
        _ if name.contains(['/', '\\', '\0']) => {
            "Directory name must be a single name without path separators"
        }
        _ if is_drive => "Directory name cannot be an absolute path",
        _ => return Ok(()),
    })
}
