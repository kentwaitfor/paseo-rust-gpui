//! Files and folders of a workspace, on their way from the daemon.
//!
//! A file comes in pieces, before or instead of an answer in text. [`open`] follows files that
//! somebody looks at.

pub mod download;
pub mod folders;
pub mod open;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::{
    FileExplorerRequest, FileExplorerRequestMode, FileExplorerResponsePayload,
    FileExplorerResponsePayloadDirectory, FileExplorerResponsePayloadDirectoryEntriesItem,
    FileExplorerResponsePayloadFile, FileExplorerResponsePayloadFileEncoding as Encoding,
    FileExplorerResponsePayloadFileKind, FileExplorerResponsePayloadKind, Number,
};
use serde::Deserialize;

use crate::connection::QuestionId;
use crate::questions::{Ask, Failure, Question};
use crate::upload::{BEGIN, END, MIDDLE};

pub type Folder = FileExplorerResponsePayloadDirectory;
pub type Entry = FileExplorerResponsePayloadDirectoryEntriesItem;

const UNKNOWN_TYPE: &str = "application/octet-stream";

/// Which file to read, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFile {
    pub workspace: String,
    /// In the workspace.
    pub path: String,
    /// The reader does not want a larger file.
    pub at_most: Option<u32>,
    /// How long all of it may take. `None` for as long as the connection lasts.
    pub patience: Option<Duration>,
    /// The reader has this revision already, so the bytes come only if there is another one.
    pub unless: Option<String>,
}

impl ReadFile {
    pub fn new(workspace: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            workspace: workspace.into(),
            path: path.into(),
            at_most: None,
            patience: FileExplorerRequest::PATIENCE,
            unless: None,
        }
    }

    /// A file that somebody named, such as in a chat: in the workspace, or anywhere with a full
    /// path. `None` if this does not say where it is.
    pub fn named(path: &str, workspace: Option<&str>) -> Option<Self> {
        let path = path.trim();
        let workspace = workspace.map(str::trim).filter(|folder| is_full(folder));
        let is_at_home = path == "~" || path.starts_with("~/") || path.starts_with("~\\");
        let folder = if path.is_empty() {
            return None;
        } else if is_at_home {
            "~".into()
        } else if is_full(path) {
            // The daemon keeps to the folder that it is given.
            let workspace = workspace.filter(|folder| is_within(path, folder));
            workspace.map(String::from).or_else(|| root_of(path))?
        } else {
            workspace?.into()
        };
        Some(Self::new(folder, path))
    }

    pub(crate) fn question(&self) -> Question {
        let mut question = Question::from(FileExplorerRequest {
            r#type: Default::default(),
            cwd: self.workspace.clone(),
            path: Some(self.path.clone()),
            mode: FileExplorerRequestMode::File,
            request_id: String::new(),
            accept_binary: Some(true),
            max_bytes: self.limit().map(i64::from),
            if_revision: self.unless.clone().filter(|revision| !revision.is_empty()),
        });
        question.patience = self.patience;
        question
    }

    fn limit(&self) -> Option<u32> {
        self.at_most.filter(|limit| *limit > 0)
    }
}

/// Whether a path is a full one, on any system.
fn is_full(path: &str) -> bool {
    path.starts_with('/') || path.starts_with("\\\\") || drive_of(path).is_some()
}

/// Such as `C:`, if a slash follows it.
fn drive_of(path: &str) -> Option<&str> {
    match path.as_bytes() {
        [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic() => path.get(..2),
        _ => None,
    }
}

fn root_of(path: &str) -> Option<String> {
    if path.starts_with('/') {
        return Some("/".into());
    }
    if let Some(drive) = drive_of(path) {
        return Some(format!("{drive}/"));
    }
    let mut parts = path.strip_prefix("\\\\")?.split('\\');
    let mut part = || parts.next().filter(|part| !part.is_empty());
    Some(format!("\\\\{}\\{}", part()?, part()?))
}

fn is_within(path: &str, folder: &str) -> bool {
    let plain = |path: &str| {
        let mut path = path.replace('\\', "/");
        if drive_of(&path).is_some() {
            path[..1].make_ascii_uppercase();
        }
        let is_root = path == "/" || path.len() == 3 && drive_of(&path).is_some();
        if !is_root {
            path.truncate(path.trim_end_matches('/').len());
        }
        path
    };
    let (path, folder) = (plain(path), plain(folder));
    if folder == "/" {
        return path.starts_with('/');
    }
    let rest = path.strip_prefix(&*folder);
    !folder.is_empty() && rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[derive(Debug, Clone, PartialEq)]
pub enum Read {
    File(FileRead),
    /// It is still the revision that the reader has.
    Same(AboutFile),
}

/// Copies share the bytes.
#[derive(Clone, PartialEq)]
pub struct FileRead {
    pub about: AboutFile,
    pub bytes: Arc<[u8]>,
}

impl fmt::Debug for FileRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FileRead({:?}, {} bytes)", self.about, self.bytes.len())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutFile {
    pub path: String,
    pub kind: FileKind,
    /// The media type, such as `image/png`.
    pub mime: String,
    pub size: u64,
    /// As the daemon wrote it. It wants the same text back when the file is written.
    pub modified_at: String,
    /// Older daemons do not tell it.
    pub revision: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Text,
    Image,
    Binary,
}

impl FileKind {
    fn of(mime: &str, is_utf8: bool) -> Self {
        if mime.starts_with("image/") {
            Self::Image
        } else if is_utf8 || mime.starts_with("text/") || mime == "application/json" {
            Self::Text
        } else {
            Self::Binary
        }
    }
}

/// The question for what is in a folder.
pub fn list(workspace: &str, path: &str) -> FileExplorerRequest {
    FileExplorerRequest {
        r#type: Default::default(),
        cwd: workspace.to_owned(),
        path: Some(path.to_owned()),
        mode: FileExplorerRequestMode::List,
        request_id: String::new(),
        accept_binary: None,
        max_bytes: None,
        if_revision: None,
    }
}

/// The answer to [`list`].
pub fn listed(answer: &FileExplorerResponsePayload) -> Result<Folder, Failure> {
    check(answer)?;
    let folder = answer.directory.clone();
    folder.ok_or_else(|| refused("Directory listing unavailable."))
}

fn check(answer: &FileExplorerResponsePayload) -> Result<(), Failure> {
    match answer.error.as_deref() {
        None | Some("") => Ok(()),
        Some(error) => Err(refused(error)),
    }
}

fn refused(error: &str) -> Failure {
    Failure::Refused {
        error: error.into(),
        code: None,
        request: None,
        in_answer: true,
    }
}

/// A part of a file, and which request it is for.
#[derive(Debug, PartialEq)]
pub(crate) struct Piece<'a> {
    pub request: Cow<'a, str>,
    pub part: Part<'a>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Part<'a> {
    Begin(Announced),
    Bytes(&'a [u8]),
    End,
}

/// What the daemon says of a file before its bytes.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Announced {
    mime: String,
    size: u64,
    encoding: Encoded,
    modified_at: String,
    revision: Option<String>,
}

#[derive(Debug, PartialEq, Deserialize)]
enum Encoded {
    #[serde(rename = "utf-8")]
    Utf8,
    #[serde(rename = "binary")]
    Binary,
}

impl<'a> Piece<'a> {
    /// `None` if these are bytes of something else.
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        let (&[kind, length], rest) = bytes.split_first_chunk()?;
        let (request, content) = rest.split_at_checked(length.into())?;
        let part = match kind {
            BEGIN => {
                let (length, about) = content.split_first_chunk()?;
                if usize::from(u16::from_be_bytes(*length)) != about.len() {
                    return None;
                }
                let about: Announced = serde_json::from_slice(about).ok()?;
                Part::Begin(Some(about).filter(|about| !about.mime.is_empty())?)
            }
            MIDDLE => Part::Bytes(content),
            END if content.is_empty() => Part::End,
            _ => return None,
        };
        let request = String::from_utf8_lossy(request);
        (!request.is_empty()).then_some(Self { request, part })
    }
}

/// Files that somebody waits for.
#[derive(Debug, Default)]
pub(crate) struct Downloads(BTreeMap<QuestionId, Download>);

#[derive(Debug)]
struct Download {
    wanted: ReadFile,
    begun: Option<(Announced, Vec<u8>)>,
}

impl Downloads {
    pub fn add(&mut self, question: QuestionId, wanted: ReadFile) {
        let begun = None;
        self.0.insert(question, Download { wanted, begun });
    }

    pub fn remove(&mut self, question: QuestionId) {
        self.0.remove(&question);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Takes a part of a file. Gives back how it went after the last one.
    pub fn take(&mut self, question: QuestionId, part: Part<'_>) -> Option<Result<Read, Failure>> {
        let download = self.0.get_mut(&question)?;
        if let Part::Begin(about) = part {
            download.begun = Some((about, vec![]));
            return None;
        }
        let (about, bytes) = download.begun.as_mut()?;
        // Daemons before 0.5.0 send it all the same.
        let limit = download.wanted.limit().map(u64::from);
        let is_too_large = limit.is_some_and(|limit| about.size > limit);
        if let Part::Bytes(more) = part {
            if !is_too_large {
                bytes.extend(more);
            }
            return None;
        }
        let (about, bytes) = download.begun.take()?;
        if is_too_large {
            return Some(Err(refused("File is too large to display")));
        }
        let received = bytes.len() as u64;
        if received != about.size {
            let expected = about.size;
            return Some(Err(Failure::Incomplete { expected, received }));
        }
        Some(Ok(Read::File(FileRead {
            about: AboutFile {
                path: download.wanted.path.clone(),
                kind: FileKind::of(&about.mime, about.encoding == Encoded::Utf8),
                mime: about.mime,
                size: about.size,
                modified_at: about.modified_at,
                revision: about.revision,
            },
            bytes: bytes.into(),
        })))
    }

    /// Reads an answer in text. `None` if nobody waits for this file.
    pub fn answered(
        &self,
        question: QuestionId,
        answer: &FileExplorerResponsePayload,
    ) -> Option<Result<Read, Failure>> {
        let wanted = &self.0.get(&question)?.wanted;
        Some(check(answer).and_then(|()| match &answer.file {
            _ if answer.not_modified == Some(true) => Ok(Read::Same(AboutFile {
                path: answer.path.clone(),
                kind: match answer.kind {
                    Some(FileExplorerResponsePayloadKind::Text) => FileKind::Text,
                    Some(FileExplorerResponsePayloadKind::Image) => FileKind::Image,
                    Some(FileExplorerResponsePayloadKind::Binary) | None => FileKind::Binary,
                },
                mime: answer.mime_type.clone().unwrap_or(UNKNOWN_TYPE.into()),
                size: answer.size.map(whole).unwrap_or_default(),
                modified_at: answer.modified_at.clone().unwrap_or_default(),
                revision: answer.revision.clone().or_else(|| wanted.unless.clone()),
            })),
            Some(file) => in_text(file).map(Read::File),
            None => Err(refused("File unavailable.")),
        }))
    }
}

/// Reads a file from a daemon that cannot send bytes.
fn in_text(file: &FileExplorerResponsePayloadFile) -> Result<FileRead, Failure> {
    let content = file.content.as_deref().unwrap_or_default();
    let bytes = match file.encoding {
        Encoding::Utf8 => content.as_bytes().to_vec(),
        Encoding::Base64 => from_base64(content)
            .ok_or_else(|| Failure::Broken(FileExplorerRequest::ANSWER.into()))?,
        Encoding::None => vec![],
    };
    Ok(FileRead {
        about: AboutFile {
            path: file.path.clone(),
            kind: match file.kind {
                FileExplorerResponsePayloadFileKind::Text => FileKind::Text,
                FileExplorerResponsePayloadFileKind::Image => FileKind::Image,
                FileExplorerResponsePayloadFileKind::Binary => FileKind::Binary,
            },
            mime: file.mime_type.clone().unwrap_or(UNKNOWN_TYPE.into()),
            size: whole(file.size),
            modified_at: file.modified_at.clone(),
            revision: file.revision.clone(),
        },
        bytes: bytes.into(),
    })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "sizes are whole and not negative"
)]
fn whole(number: Number) -> u64 {
    number.0 as u64
}

/// `None` if there are other letters in it, also spaces.
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let (mut all, mut bits) = (0_u32, 0);
    for letter in text.bytes() {
        let digit = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        all = all << 6 | u32::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((all >> bits) as u8);
            all &= (1 << bits) - 1;
        }
    }
    // One letter alone is less than a byte.
    (text.len() % 4 != 1).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_read() {
        let read = ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg"].map(|text| from_base64(text).unwrap());
        assert_eq!(read, ["", "f", "fo", "foo", "foob"].map(str::as_bytes));
        let all = from_base64("AAECAwQF+/8=");
        assert_eq!(all, Some(vec![0, 1, 2, 3, 4, 5, 251, 255]));
        assert_eq!(["Z", "Z!==", "Zm9vY"].map(from_base64), [None, None, None]);
    }

    #[test]
    fn a_named_file_is_looked_for_where_the_original_does() {
        for (path, workspace, folder) in [
            (" /a/b.png ", None, Some("/")),
            ("/work/app/b.png", Some("/work/app/"), Some("/work/app/")),
            ("/work/app", Some("/work/app/"), Some("/work/app/")),
            ("/work/apple.png", Some("/work/app"), Some("/")),
            ("b.png", Some(" /work/app "), Some("/work/app")),
            ("~/b.png", Some("/work/app"), Some("~")),
            ("~b.png", Some("/work/app"), Some("/work/app")),
            (r"c:\b.png", None, Some("c:/")),
            (r"c:\x\b.png", Some("C:/x"), Some("C:/x")),
            (r"\\pc\all\b", None, Some(r"\\pc\all")),
            (r"\\pc", None, None),
            ("b.png", None, None),
            ("b.png", Some("app"), None),
            (" ", Some("/work/app"), None),
        ] {
            let named = ReadFile::named(path, workspace);
            let expected = folder.map(|folder| ReadFile::new(folder, path.trim()));
            assert_eq!(named, expected, "{path} in {workspace:?}");
        }
    }

    #[test]
    fn bytes_of_something_else_are_left_alone() {
        for bytes in [
            &[][..],
            &[MIDDLE],
            // No request, or one that is cut.
            &[MIDDLE, 0, b'a'],
            &[MIDDLE, 3, b'a'],
            &[END, 1, b'a', 0],
            // A description of another length, one that is no JSON, and none.
            &[BEGIN, 1, b'a', 0, 9, b'{', b'}'],
            &[BEGIN, 1, b'a', 0, 2, b'{', b'}'],
            &[BEGIN, 1, b'a'],
            &[0x01, 1, b'a'],
            &[0x40, 1, b'a'],
        ] {
            assert_eq!(Piece::read(bytes), None, "{bytes:?}");
        }
        let piece = Piece::read(&[MIDDLE, 1, b'a', 7]).unwrap();
        assert_eq!(piece.part, Part::Bytes(&[7]));
    }
}
