//! Files on their way from the daemon.
//!
//! A file comes in pieces, each with the ID of its request, and nothing else follows the last one.
//! Daemons that can't do that put the file into an answer.

use std::collections::HashMap;
use std::sync::Arc;

use paseo_protocol::{
    FileExplorerRequest, FileExplorerRequestMode, FileExplorerRequestType,
    FileExplorerResponsePayloadFileEncoding, SessionOutboundMessage,
};
use serde::Deserialize;

use crate::questions::Failure;
use crate::upload::File;

const BEGIN: u8 = 0x10;
const MIDDLE: u8 = 0x11;
const END: u8 = 0x12;

pub(crate) const ANSWER: &str = "file_explorer_response";

#[derive(Debug, Deserialize)]
struct About {
    mime: String,
    size: usize,
}

#[derive(Debug)]
struct Download {
    about: About,
    bytes: Vec<u8>,
}

/// The files that are coming, by the IDs of their requests.
#[derive(Debug, Default)]
pub(crate) struct Downloads(HashMap<String, Download>);

/// All pieces have come.
pub(crate) struct Complete {
    pub mime: String,
    pub bytes: Arc<[u8]>,
}

/// A piece of a file, as it is on the wire.
pub(crate) struct Piece<'a> {
    kind: u8,
    pub request: &'a str,
    content: &'a [u8],
}

impl<'a> Piece<'a> {
    /// `None` for bytes that are something else.
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        let (&[kind @ BEGIN..=END, length], rest) = bytes.split_first_chunk()? else {
            return None;
        };
        let (request, content) = rest.split_at_checked(length.into())?;
        let request = str::from_utf8(request).ok()?;
        Some(Self {
            kind,
            request,
            content,
        })
    }
}

impl Downloads {
    /// Takes a piece of a file that somebody waits for. The last one gives the file, or says why
    /// there is none.
    pub fn take(&mut self, piece: &Piece<'_>) -> Option<Result<Complete, Failure>> {
        match piece.kind {
            BEGIN => {
                let about = piece.content.get(2..);
                let about = about.and_then(|about| serde_json::from_slice::<About>(about).ok())?;
                let bytes = vec![];
                self.0
                    .insert(piece.request.into(), Download { about, bytes });
                None
            }
            MIDDLE => {
                let file = self.0.get_mut(piece.request)?;
                file.bytes.extend(piece.content);
                None
            }
            _ => {
                let Download { about, bytes } = self.0.remove(piece.request)?;
                if bytes.len() != about.size {
                    return Some(Err(Failure::Broken(ANSWER.into())));
                }
                Some(Ok(Complete {
                    mime: about.mime,
                    bytes: bytes.into(),
                }))
            }
        }
    }

    pub fn remove(&mut self, request: &str) {
        self.0.remove(request);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Asks for a file. Paths begin with `/`, `~` or a drive, unless they are in `folder`.
#[must_use]
pub fn request(folder: Option<&str>, path: &str) -> Option<FileExplorerRequest> {
    let path = path.trim();
    let is_at_home = path == "~" || path.starts_with("~/") || path.starts_with("~\\");
    let root = if path.is_empty() {
        return None;
    } else if is_at_home {
        "~".into()
    } else if let Some(root) = root(path) {
        // The daemon lets files of a workspace through that it would not find from the root.
        let folder = folder.filter(|folder| is_within(path, folder));
        folder.map_or(root, String::from)
    } else {
        folder.filter(|folder| root(folder).is_some())?.into()
    };
    Some(FileExplorerRequest {
        r#type: FileExplorerRequestType::FileExplorerRequest,
        cwd: root,
        path: Some(path.into()),
        mode: FileExplorerRequestMode::File,
        request_id: String::new(),
        accept_binary: Some(true),
        max_bytes: None,
        if_revision: None,
    })
}

/// Where a full path begins, on any system. `None` if it is not one.
fn root(path: &str) -> Option<String> {
    let is_slash = |letter: &char| matches!(letter, '/' | '\\');
    if path.starts_with('/') {
        return Some("/".into());
    }
    if let Some(share) = path.strip_prefix("\\\\") {
        let mut parts = share.split('\\').filter(|part| !part.is_empty());
        let (server, name) = (parts.next()?, parts.next()?);
        return Some(format!("\\\\{server}\\{name}"));
    }
    let mut letters = path.chars();
    let drive = letters.next().filter(char::is_ascii_alphabetic)?;
    letters.next().filter(|letter| *letter == ':')?;
    letters.next().filter(is_slash)?;
    Some(format!("{drive}:/"))
}

fn is_within(path: &str, folder: &str) -> bool {
    let plain = |path: &str| {
        let mut path = path.replace('\\', "/");
        if path.get(1..3) == Some(":/") {
            path[..1].make_ascii_uppercase();
        }
        path
    };
    let (path, folder) = (plain(path), plain(folder.trim()));
    let folder = folder.trim_end_matches('/');
    let rest = path.strip_prefix(folder);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The file in an answer, which is how older daemons send it.
pub fn read_answer(answer: &SessionOutboundMessage) -> Result<File, Failure> {
    let broken = || Failure::Broken(ANSWER.into());
    let SessionOutboundMessage::FileExplorerResponse(answer) = answer else {
        return Err(broken());
    };
    let refused = |error: &str| Failure::Refused {
        error: error.into(),
        code: None,
        request: Some("file_explorer_request".into()),
        in_answer: true,
    };
    let said = &answer.payload;
    if let Some(error) = said.error.as_deref().filter(|error| !error.is_empty()) {
        return Err(refused(error));
    }
    let Some(file) = &said.file else {
        return Err(refused("File unavailable."));
    };
    let content = file.content.as_deref().unwrap_or_default();
    let bytes = match file.encoding {
        FileExplorerResponsePayloadFileEncoding::Base64 => {
            from_base64(content).ok_or_else(broken)?
        }
        FileExplorerResponsePayloadFileEncoding::Utf8 => content.into(),
        FileExplorerResponsePayloadFileEncoding::None => vec![],
    };
    let mime = file.mime_type.clone();
    Ok(File {
        name: file.path.clone(),
        mime: mime.unwrap_or_else(|| "application/octet-stream".into()),
        bytes: bytes.into(),
    })
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=').as_bytes();
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    for four in text.chunks(4) {
        let mut all = 0;
        for (place, letter) in four.iter().enumerate() {
            let digit = match letter {
                b'A'..=b'Z' => letter - b'A',
                b'a'..=b'z' => letter - b'a' + 26,
                b'0'..=b'9' => letter - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            all |= u32::from(digit) << (18 - 6 * place);
        }
        let [_, three @ ..] = all.to_be_bytes();
        bytes.extend(&three[..four.len() - 1]);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_read() {
        let read = ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="].map(|text| from_base64(text).unwrap());
        assert_eq!(read, [&b""[..], b"f", b"fo", b"foo", b"foob"]);
        assert_eq!(from_base64("+/8=").unwrap(), [251, 255]);
        assert_eq!(from_base64("?"), None);
    }

    #[test]
    fn a_file_is_asked_for_where_the_daemon_can_find_it() {
        let asked = |folder, path| {
            let asked = request(folder, path)?;
            Some((asked.cwd, asked.path?))
        };
        let of = |cwd: &str, path: &str| Some((cwd.to_owned(), path.to_owned()));
        let folder = Some("/work/app");
        assert_eq!(asked(None, " /a/b.png "), of("/", "/a/b.png"));
        assert_eq!(
            asked(folder, "/work/app/b.png"),
            of("/work/app", "/work/app/b.png")
        );
        assert_eq!(asked(folder, "/work/apple.png"), of("/", "/work/apple.png"));
        assert_eq!(asked(folder, "b.png"), of("/work/app", "b.png"));
        assert_eq!(asked(folder, "~/b.png"), of("~", "~/b.png"));
        assert_eq!(asked(None, "c:\\b.png"), of("c:/", "c:\\b.png"));
        assert_eq!(
            asked(Some("C:/x"), "c:\\x\\b.png"),
            of("C:/x", "c:\\x\\b.png")
        );
        assert_eq!(
            asked(None, "\\\\pc\\all\\b"),
            of("\\\\pc\\all", "\\\\pc\\all\\b")
        );
        assert_eq!(asked(None, "b.png"), None);
        assert_eq!(asked(folder, "  "), None);
    }
}
