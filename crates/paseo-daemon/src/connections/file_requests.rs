//! Requests about the files of a workspace.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use paseo_core::files::Kind;
use paseo_core::suggestions::Area;
use paseo_protocol::{
    DirectorySuggestionsRequest, DirectorySuggestionsRequestMatchMode,
    DirectorySuggestionsResponse, DirectorySuggestionsResponsePayload,
    DirectorySuggestionsResponsePayloadEntriesItem as Suggestion,
    DirectorySuggestionsResponsePayloadEntriesItemKind as SuggestionKind, FileExplorerRequest,
    FileExplorerRequestMode, FileExplorerResponse, FileExplorerResponsePayload,
    FileExplorerResponsePayloadDirectory as Listed,
    FileExplorerResponsePayloadDirectoryEntriesItem as Item,
    FileExplorerResponsePayloadDirectoryEntriesItemKind as ItemKind,
    FileExplorerResponsePayloadFile as Content,
    FileExplorerResponsePayloadFileEncoding as ContentEncoding,
    FileExplorerResponsePayloadFileKind as ContentKind, FileExplorerResponsePayloadKind,
    FileExplorerResponsePayloadMode as Mode, SessionOutboundMessage,
};

use super::Daemon;
use super::frames::{self, Begin, Encoding, Part};
use super::outbox::Outbox;
use crate::adapters::folder::{self, About, FolderError, Open, Place};
use crate::adapters::suggest::{self, Asked, Found};

/// Why a client does not get a file.
#[derive(Debug, thiserror::Error)]
enum Refusal {
    #[error("cwd is required")]
    NoFolder,
    #[error("Access to Paseo daemon state is not allowed")]
    Secret,
    #[error("File is too large to display")]
    TooLarge,
    #[error(transparent)]
    Folder(#[from] FolderError),
    #[error("the daemon could not read the file")]
    Stopped,
}

/// Reads or lists for a client. `None` if the file went out in pieces, so that there is nothing
/// more to say.
pub async fn explore(
    daemon: &Daemon,
    request: FileExplorerRequest,
    outbox: &Outbox,
) -> Option<SessionOutboundMessage> {
    let folder = request.cwd.trim().to_owned();
    let mut payload = FileExplorerResponsePayload {
        cwd: folder.clone(),
        path: request.path.clone().unwrap_or_else(|| ".".into()),
        mode: match request.mode {
            FileExplorerRequestMode::List => Mode::List,
            FileExplorerRequestMode::File => Mode::File,
        },
        directory: None,
        file: None,
        error: None,
        request_id: request.request_id.clone(),
        not_modified: None,
        revision: None,
        modified_at: None,
        size: None,
        mime_type: None,
        kind: None,
    };
    let answer = if folder.is_empty() {
        payload.cwd = request.cwd.clone();
        Err(Refusal::NoFolder)
    } else {
        let places = Places::new(daemon, &folder, &payload.path);
        read(places, request, outbox).await
    };
    match answer {
        Ok(Answer::Sent) => return None,
        Ok(Answer::Folder(directory)) => {
            payload.path.clone_from(&directory.path);
            payload.directory = Some(directory);
        }
        Ok(Answer::File(file)) => {
            payload.path.clone_from(&file.path);
            payload.file = Some(file);
        }
        Ok(Answer::Same(about)) => {
            payload.path = about.name;
            payload.not_modified = Some(true);
            payload.revision = Some(about.revision);
            payload.modified_at = Some(about.modified_at);
            payload.size = Some((about.size as f64).into());
            payload.mime_type = Some(about.mime.into());
            payload.kind = Some(match about.kind {
                Kind::Text => FileExplorerResponsePayloadKind::Text,
                Kind::Image => FileExplorerResponsePayloadKind::Image,
                Kind::Binary => FileExplorerResponsePayloadKind::Binary,
            });
        }
        Err(refusal) => payload.error = Some(refusal.to_string()),
    }
    let answer = FileExplorerResponse {
        r#type: Default::default(),
        payload,
    };
    Some(SessionOutboundMessage::FileExplorerResponse(Box::new(
        answer,
    )))
}

/// Files and folders for what somebody types.
pub async fn suggest(
    daemon: &Daemon,
    request: DirectorySuggestionsRequest,
) -> SessionOutboundMessage {
    let folder = request.cwd.as_deref().map(str::trim);
    let folder = folder.filter(|folder| !folder.is_empty());
    let asked = Asked {
        folder: daemon.workspaces.absolute(folder.unwrap_or("~")),
        typed: request.query,
        area: match folder {
            Some(_) => Area::Workspace,
            None => Area::Home,
        },
        files: request.include_files == Some(true),
        folders: request.include_directories != Some(false),
        by_end: request.match_mode == Some(DirectorySuggestionsRequestMatchMode::Suffix),
        limit: request.limit.map_or(30, |limit| {
            usize::try_from(limit).unwrap_or(1).clamp(1, 100)
        }),
    };
    let base = PathBuf::from(&asked.folder);
    let mut found = suggest::search(asked).await;
    found.retain(|one| !folder::is_secret(daemon.workspaces.home(), &base.join(&one.path)));
    let folders = found.iter().filter(|one| one.is_folder);
    let payload = DirectorySuggestionsResponsePayload {
        directories: folders.map(|one| one.path.clone()).collect(),
        entries: Some(found.into_iter().map(suggestion).collect()),
        error: None,
        request_id: request.request_id,
    };
    let answer = DirectorySuggestionsResponse {
        r#type: Default::default(),
        payload,
    };
    SessionOutboundMessage::DirectorySuggestionsResponse(Box::new(answer))
}

fn suggestion(found: Found) -> Suggestion {
    Suggestion {
        path: found.path,
        kind: match found.is_folder {
            true => SuggestionKind::Directory,
            false => SuggestionKind::File,
        },
    }
}

enum Answer {
    Folder(Listed),
    File(Content),
    /// The client has this version already.
    Same(About),
    Sent,
}

struct Places {
    home: PathBuf,
    folder: PathBuf,
    asked: PathBuf,
}

impl Places {
    fn new(daemon: &Daemon, folder: &str, asked: &str) -> Self {
        let folder = daemon.workspaces.absolute(folder);
        Self {
            home: daemon.workspaces.home().to_owned(),
            asked: daemon.workspaces.within(Path::new(&folder), asked).into(),
            folder: folder.into(),
        }
    }

    fn find(&self) -> Result<Place, Refusal> {
        if folder::is_secret(&self.home, &self.asked) {
            return Err(Refusal::Secret);
        }
        Ok(folder::find(&self.folder, &self.asked)?)
    }

    fn list(&self) -> Result<Listed, Refusal> {
        let place = self.find()?;
        let entries = folder::list(&self.folder, &place)?;
        let open =
            |one: &folder::Entry| !folder::is_secret(&self.home, &self.folder.join(&one.path));
        let item = |one: folder::Entry| Item {
            name: one.name,
            path: one.path,
            kind: match one.is_folder {
                true => ItemKind::Directory,
                false => ItemKind::File,
            },
            size: (one.size as f64).into(),
            modified_at: one.modified_at,
        };
        Ok(Listed {
            path: place.name,
            entries: entries.into_iter().filter(open).map(item).collect(),
        })
    }
}

async fn read(
    places: Places,
    request: FileExplorerRequest,
    outbox: &Outbox,
) -> Result<Answer, Refusal> {
    if matches!(request.mode, FileExplorerRequestMode::List) {
        return aside(move || places.list().map(Answer::Folder)).await;
    }
    let limit = request
        .max_bytes
        .and_then(|limit| u64::try_from(limit).ok());
    let has = request.if_revision;
    let pieces = request.accept_binary == Some(true);
    let checked = aside(move || {
        let place = places.find()?;
        if limit.is_some() || has.is_some() {
            let about = folder::open(&place, false)?.about;
            if limit.is_some_and(|limit| about.size > limit) {
                return Err(Refusal::TooLarge);
            }
            if has.is_some_and(|has| has == about.revision) {
                return Ok(Err(Answer::Same(about)));
            }
        }
        let open = folder::open(&place, true)?;
        if pieces {
            return Ok(Ok(open));
        }
        Ok(Err(Answer::File(content(&open)?)))
    });
    match checked.await? {
        Ok(open) => stream(open, &request.request_id, outbox).await,
        Err(answer) => Ok(answer),
    }
}

fn content(open: &Open) -> Result<Content, Refusal> {
    let about = open.about.clone();
    let (kind, encoding, content) = match about.kind {
        Kind::Text => {
            let text = String::from_utf8_lossy(&open.bytes()?).into_owned();
            (ContentKind::Text, ContentEncoding::Utf8, Some(text))
        }
        Kind::Image => {
            let bytes = BASE64_STANDARD.encode(open.bytes()?);
            (ContentKind::Image, ContentEncoding::Base64, Some(bytes))
        }
        Kind::Binary => (ContentKind::Binary, ContentEncoding::None, None),
    };
    Ok(Content {
        path: about.name,
        kind,
        encoding,
        content,
        mime_type: Some(about.mime.into()),
        size: (about.size as f64).into(),
        modified_at: about.modified_at,
        revision: Some(about.revision),
    })
}

/// Sends a file piece by piece, each after the one before is out, so that a large file does not
/// fill the memory.
async fn stream(open: Open, request: &str, outbox: &Outbox) -> Result<Answer, Refusal> {
    let about = open.about.clone();
    let begin = Begin {
        mime: about.mime.into(),
        size: about.size,
        encoding: match about.kind {
            Kind::Text => Encoding::Text,
            Kind::Image | Kind::Binary => Encoding::Binary,
        },
        modified_at: about.modified_at,
        revision: Some(about.revision),
    };
    let send = async |part: Part<'_>| match frames::write(request, &part) {
        Some(frame) => outbox.bytes(frame).await,
        None => false,
    };
    let open = Arc::new(open);
    let mut at = 0;
    let mut here = send(Part::Begin(begin)).await;
    while here {
        let file = Arc::clone(&open);
        let piece = aside(move || Ok(file.piece(at)?)).await?;
        let Some(piece) = piece else {
            send(Part::End).await;
            break;
        };
        at += piece.len() as u64;
        here = send(Part::Chunk(&piece)).await;
    }
    Ok(Answer::Sent)
}

/// Reads the disk without holding up others.
async fn aside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Refusal> + Send + 'static,
) -> Result<T, Refusal> {
    let work = tokio::task::spawn_blocking(work).await;
    work.unwrap_or(Err(Refusal::Stopped))
}
