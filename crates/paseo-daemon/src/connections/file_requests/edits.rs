//! Requests that change the files of a workspace.

use std::path::Path;

use paseo_protocol::{
    FileEntryCreateRequest, FileEntryCreateRequestKind, FileEntryCreateResponse,
    FileEntryCreateResponsePayload, FileEntryDeleteRequest, FileEntryDeleteResponse,
    FileEntryDeleteResponsePayload, FileEntryDuplicateRequest, FileEntryDuplicateResponse,
    FileEntryDuplicateResponsePayload, FileEntryRenameRequest, FileEntryRenameResponse,
    FileEntryRenameResponsePayload, FileVersion, FileVersionMissing, FileVersionReady,
    FileWriteRequest, FileWriteRequestContentEncoding, FileWriteResponse, FileWriteResponsePayload,
    FileWriteResult, FileWriteResultConflict, FileWriteResultError, FileWriteResultWritten,
    SessionOutboundMessage as Answer,
};

use super::{Places, Refusal, aside};
use crate::adapters::folder;
use crate::adapters::folder::edit::{self, Before, Version, Written};
use crate::adapters::icons::from_base64;
use crate::connections::Daemon;
use crate::connections::outbox::Outbox;

impl Places {
    /// An error if the client may not touch this.
    fn check(self) -> Result<Self, Refusal> {
        match folder::is_secret(&self.home, &self.asked, self.owner) {
            true => Err(Refusal::Secret),
            false => Ok(self),
        }
    }

    fn place(&self) -> Result<folder::Place, folder::FolderError> {
        folder::find(&self.folder, &self.asked)
    }
}

/// Writes a file that the client read before.
pub async fn write(daemon: &Daemon, request: FileWriteRequest, outbox: &Outbox) -> Answer {
    let places = Places::new(daemon, &request.cwd, &request.path, outbox);
    let cwd = places.folder.to_string_lossy().into_owned();
    let written = aside(move || {
        let places = places.check()?;
        let is_text = request.content_encoding != Some(FileWriteRequestContentEncoding::Base64);
        let bytes = match is_text {
            true => request.content.into_bytes(),
            false => from_base64(&request.content),
        };
        let before = Before {
            modified_at: &request.expected_modified_at,
            revision: request.expected_revision.as_deref(),
        };
        let place = places.place();
        let name = place.as_ref().ok().map(|place| place.name.clone());
        let written = edit::write(place, &bytes, is_text, &before)?;
        Ok((written, name))
    });
    let result = match written.await {
        Ok((Written::Done(version), _)) => {
            FileWriteResult::Written(Box::new(FileWriteResultWritten {
                status: Default::default(),
                modified_at: version.modified_at,
                size: (version.size as f64).into(),
                revision: Some(version.revision),
            }))
        }
        Ok((Written::Conflict(version), name)) => {
            let version = describe(version, cwd, request.path, name);
            FileWriteResult::Conflict(Box::new(FileWriteResultConflict {
                status: Default::default(),
                version,
            }))
        }
        Err(refusal) => FileWriteResult::Error(Box::new(FileWriteResultError {
            status: Default::default(),
            error: refusal.to_string(),
        })),
    };
    Answer::FsFileWriteResponse(Box::new(FileWriteResponse {
        r#type: Default::default(),
        payload: FileWriteResponsePayload {
            result,
            request_id: request.request_id,
        },
    }))
}

fn describe(
    version: Option<Version>,
    cwd: String,
    asked: String,
    name: Option<String>,
) -> FileVersion {
    match version {
        Some(version) => FileVersion::Ready(Box::new(FileVersionReady {
            status: Default::default(),
            cwd,
            path: name.unwrap_or(asked),
            size: i64::try_from(version.size).unwrap_or(i64::MAX),
            modified_at: version.modified_at,
            revision: Some(version.revision),
            kind: None,
            mime_type: None,
        })),
        None => FileVersion::Missing(Box::new(FileVersionMissing {
            status: Default::default(),
            cwd,
            path: asked,
        })),
    }
}

/// The path that a client gets back, or why there is none.
fn parts(done: Result<String, Refusal>) -> (Option<String>, Option<String>) {
    match done {
        Ok(path) => (Some(path), None),
        Err(refusal) => (None, Some(refusal.to_string())),
    }
}

/// Makes an empty file or folder.
pub async fn make(daemon: &Daemon, request: FileEntryCreateRequest, outbox: &Outbox) -> Answer {
    let (cwd, parent) = (&request.cwd, &request.parent_path);
    let places = Places::new(daemon, cwd, parent, outbox);
    let new = Places::new(daemon, cwd, &format!("{parent}/{}", request.name), outbox);
    let (name, kind) = (request.name, request.kind);
    let made = aside(move || {
        let places = places.check()?;
        new.check()?;
        let is_folder = kind == FileEntryCreateRequestKind::Directory;
        Ok(edit::make(places.place(), &name, is_folder)?)
    });
    let (path, error) = parts(made.await);
    Answer::FsEntryCreateResponse(Box::new(FileEntryCreateResponse {
        r#type: Default::default(),
        payload: FileEntryCreateResponsePayload {
            cwd: request.cwd,
            parent_path: request.parent_path,
            path,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }))
}

pub async fn rename(daemon: &Daemon, request: FileEntryRenameRequest, outbox: &Outbox) -> Answer {
    let places = Places::new(daemon, &request.cwd, &request.path, outbox);
    let parent = Path::new(&request.path).parent();
    let parent = parent.map(|parent| parent.to_string_lossy());
    let parent = parent.filter(|parent| !parent.is_empty());
    let new = format!("{}/{}", parent.as_deref().unwrap_or("."), request.name);
    let new = Places::new(daemon, &request.cwd, &new, outbox);
    let (name, folder) = (request.name, places.folder.clone());
    let checked = aside(move || {
        let places = places.check()?;
        new.check()?;
        Ok(edit::check_rename(&places.folder, places.place(), &name)?)
    });
    let renamed = match checked.await {
        Ok(renaming) => renaming.run(&folder).await.map_err(Refusal::from),
        Err(refusal) => Err(refusal),
    };
    let (renamed_path, error) = parts(renamed);
    Answer::FsEntryRenameResponse(Box::new(FileEntryRenameResponse {
        r#type: Default::default(),
        payload: FileEntryRenameResponsePayload {
            cwd: request.cwd,
            path: request.path,
            renamed_path,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }))
}

pub async fn duplicate(
    daemon: &Daemon,
    request: FileEntryDuplicateRequest,
    outbox: &Outbox,
) -> Answer {
    let places = Places::new(daemon, &request.cwd, &request.path, outbox);
    let copied = aside(move || {
        let places = places.check()?;
        Ok(edit::duplicate(&places.folder, places.place())?)
    });
    let (duplicated_path, error) = parts(copied.await);
    Answer::FsEntryDuplicateResponse(Box::new(FileEntryDuplicateResponse {
        r#type: Default::default(),
        payload: FileEntryDuplicateResponsePayload {
            cwd: request.cwd,
            path: request.path,
            duplicated_path,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }))
}

pub async fn delete(daemon: &Daemon, request: FileEntryDeleteRequest, outbox: &Outbox) -> Answer {
    let places = Places::new(daemon, &request.cwd, &request.path, outbox);
    let deleted = aside(move || {
        let places = places.check()?;
        Ok(edit::delete(&places.folder, places.place())?)
    });
    let (_, error) = parts(deleted.await);
    Answer::FsEntryDeleteResponse(Box::new(FileEntryDeleteResponse {
        r#type: Default::default(),
        payload: FileEntryDeleteResponsePayload {
            cwd: request.cwd,
            path: request.path,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }))
}
