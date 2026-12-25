//! Requests about the files of a workspace.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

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
    FileExplorerResponsePayloadMode as Mode, FileSubscribeRequest, FileSubscribeResponse,
    FileSubscribeResponsePayload, FileUnsubscribeRequest, FileUnsubscribeResponse,
    FileUnsubscribeResponsePayload, FileUpdate, FileUpdatePayload, FileVersion, FileVersionError,
    FileVersionMissing, FileVersionReady, FileVersionReadyKind, SessionOutboundMessage,
};

use tokio::sync::oneshot::error::TryRecvError;

use super::frames::{self, Begin, Encoding, Part};
use super::outbox::Outbox;
use super::{Daemon, subscription_id};
use crate::adapters::folder::edit::EditError;
use crate::adapters::folder::{self, About, FolderError, Open, Place};
use crate::adapters::suggest::{self, Asked, Found};

mod edits;
mod offers;

pub use edits::{delete, duplicate, make, rename, write};
pub use offers::offer;

/// How often an open file is looked at. That costs next to nothing, and unlike the notices of the
/// system it works in every folder, also after the folder was moved.
const LOOK: Duration = Duration::from_millis(250);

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
    #[error(transparent)]
    Edit(#[from] EditError),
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
        let places = Places::new(daemon, &folder, &payload.path, outbox);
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

/// Tells a client about a file, and again after every change of it.
pub async fn follow(daemon: &Daemon, request: FileSubscribeRequest, outbox: &Outbox) {
    let id = subscription_id::new(request.subscription_id.as_deref());
    let mut ended = outbox.follow_file(id.clone());
    let _looking = (daemon.workspaces).keep_looking(&request.cwd, outbox.looker());
    let places = Arc::new(Places::new(daemon, &request.cwd, &request.path, outbox));
    let asked = request.path;
    let look = async || {
        let (places, asked) = (Arc::clone(&places), asked.clone());
        aside(move || {
            // The state first, so that a change between the two is seen the next time.
            let state = folder::state(&places.asked);
            Ok((state, places.version(asked)?))
        })
        .await
    };
    let first = look().await;
    let is_open = first.is_ok();
    let (mut state, mut told) = first.unwrap_or_else(|refusal| {
        outbox.release(&id);
        let error = FileVersionError {
            status: Default::default(),
            cwd: request.cwd,
            path: asked.clone(),
            error: refusal.to_string(),
        };
        (None, FileVersion::Error(Box::new(error)))
    });
    let answer = FileSubscribeResponse {
        r#type: Default::default(),
        payload: FileSubscribeResponsePayload {
            subscription_id: id.clone(),
            initial: told.clone(),
            request_id: request.request_id,
        },
    };
    let answer = SessionOutboundMessage::FsFileSubscribeResponse(Box::new(answer));
    outbox.send(answer).await;
    if !is_open {
        return;
    }
    loop {
        tokio::select! {
            _ = &mut ended => return,
            () = outbox.gone() => return,
            () = tokio::time::sleep(LOOK) => {}
        }
        let path = places.asked.clone();
        let now = aside(move || Ok(folder::state(&path))).await;
        if now.is_ok_and(|now| now == state) {
            continue;
        }
        let Ok((now, version)) = look().await else {
            continue;
        };
        state = now;
        if is_same(&told, &version) {
            continue;
        }
        told = version.clone();
        let news = FileUpdate {
            r#type: Default::default(),
            payload: FileUpdatePayload {
                subscription_id: id.clone(),
                version,
            },
        };
        if ended.try_recv() != Err(TryRecvError::Empty) {
            return;
        }
        outbox
            .send(SessionOutboundMessage::FsFileUpdate(Box::new(news)))
            .await;
    }
}

/// Whether two looks at a file say the same. The reason of an error is no news.
fn is_same(one: &FileVersion, other: &FileVersion) -> bool {
    match (one, other) {
        (FileVersion::Ready(one), FileVersion::Ready(other)) => one.revision == other.revision,
        (FileVersion::Missing(_), FileVersion::Missing(_))
        | (FileVersion::Error(_), FileVersion::Error(_)) => true,
        _ => false,
    }
}

pub fn unfollowed(request: FileUnsubscribeRequest) -> SessionOutboundMessage {
    let answer = FileUnsubscribeResponse {
        r#type: Default::default(),
        payload: FileUnsubscribeResponsePayload {
            subscription_id: request.subscription_id,
            request_id: request.request_id,
        },
    };
    SessionOutboundMessage::FsFileUnsubscribeResponse(Box::new(answer))
}

/// Files and folders for what somebody types.
pub async fn suggest(
    daemon: &Daemon,
    request: DirectorySuggestionsRequest,
    outbox: &Outbox,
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
    let (home, owner) = (
        daemon.workspaces.home(),
        outbox.session.rights().reach_daemon_files(),
    );
    found.retain(|one| !folder::is_secret(home, &base.join(&one.path), owner));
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
    /// Whether the client may see the daemon's own files.
    owner: bool,
}

impl Places {
    fn new(daemon: &Daemon, folder: &str, asked: &str, outbox: &Outbox) -> Self {
        let folder = daemon.workspaces.absolute(folder.trim());
        Self {
            home: daemon.workspaces.home().to_owned(),
            asked: daemon.workspaces.within(Path::new(&folder), asked).into(),
            folder: folder.into(),
            owner: outbox.session.rights().reach_daemon_files(),
        }
    }

    fn find(&self) -> Result<Place, Refusal> {
        if folder::is_secret(&self.home, &self.asked, self.owner) {
            return Err(Refusal::Secret);
        }
        Ok(folder::find(&self.folder, &self.asked)?)
    }

    /// What a client hears about the file. An error if it may not hear of it at all.
    fn version(&self, asked: String) -> Result<FileVersion, Refusal> {
        let place = self.find()?;
        let cwd = self.folder.to_string_lossy().into_owned();
        Ok(match folder::open(&place, false).map(|open| open.about) {
            Ok(about) => FileVersion::Ready(Box::new(FileVersionReady {
                status: Default::default(),
                cwd,
                path: about.name,
                size: i64::try_from(about.size).unwrap_or(i64::MAX),
                modified_at: about.modified_at,
                revision: Some(about.revision),
                kind: Some(match about.kind {
                    Kind::Text => FileVersionReadyKind::Text,
                    Kind::Image => FileVersionReadyKind::Image,
                    Kind::Binary => FileVersionReadyKind::Binary,
                }),
                mime_type: Some(about.mime.into()),
            })),
            Err(error) if error.is_missing() => {
                FileVersion::Missing(Box::new(FileVersionMissing {
                    status: Default::default(),
                    cwd,
                    path: asked,
                }))
            }
            Err(error) => FileVersion::Error(Box::new(FileVersionError {
                status: Default::default(),
                cwd,
                path: asked,
                error: error.to_string(),
            })),
        })
    }

    fn list(&self) -> Result<Listed, Refusal> {
        let place = self.find()?;
        let entries = folder::list(&self.folder, &place)?;
        let open = |one: &folder::Entry| {
            !folder::is_secret(&self.home, &self.folder.join(&one.path), self.owner)
        };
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

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::{Value, json};

    use super::super::lists::tests::daemon;
    use super::super::outbox::{Inbox, Outgoing};
    use super::super::provider_requests::Form;
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::connections::sessions::Session;

    async fn next(inbox: &mut Inbox) -> Value {
        let next = tokio::time::timeout(Duration::from_secs(10), inbox.queue.recv());
        let Outgoing::Text(mut text) = next.await.unwrap().unwrap() else {
            panic!("not a message")
        };
        serde_json::from_str::<Value>(&text.take()).unwrap()["message"].take()
    }

    #[tokio::test]
    async fn a_client_hears_when_a_file_changes_goes_and_comes_back() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        let place = folder.0.join("work");
        fs::create_dir(&place).unwrap();
        let file = place.join("a.txt");
        fs::write(&file, "one").unwrap();
        let (outbox, mut inbox) = Outbox::new(&daemon.updates, Session::of("c"), Form::default());
        let ask = json!({ "type": "fs.file.subscribe.request", "requestId": "r",
            "cwd": place, "path": "a.txt", "subscriptionId": "s" });
        let ask = serde_json::from_value(ask).unwrap();
        let hear = async {
            let first = next(&mut inbox).await;
            assert_eq!(first["payload"]["initial"]["size"], 3, "{first}");
            fs::write(&file, "three").unwrap();
            let news = next(&mut inbox).await;
            assert_eq!(news["payload"]["version"]["size"], 5, "{news}");
            fs::remove_file(&file).unwrap();
            let news = next(&mut inbox).await;
            assert_eq!(news["payload"]["version"]["status"], "missing", "{news}");
            fs::write(&file, "").unwrap();
            let news = next(&mut inbox).await;
            assert_eq!(news["payload"]["version"]["status"], "ready", "{news}");
            outbox.release("s");
        };
        // The first one ends once the client wants no more news.
        tokio::join!(follow(&daemon, ask, &outbox), hear);
    }
}
