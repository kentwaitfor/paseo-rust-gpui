//! Files that the user wants to keep on the own device.

use paseo_protocol::{FileDownloadTokenRequest, FileDownloadTokenResponsePayload};

use super::{Read, ReadFile};
use crate::questions::Failure;

/// Why a file did not come, in words for the user.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum NotDownloaded {
    #[error(transparent)]
    NotAsked(#[from] Failure),
    #[error("{}", .0.as_deref().unwrap_or("Failed to request download token."))]
    Refused(Option<String>),
    #[error("Failed to download file (HTTP {0}).")]
    Status(u16),
    #[error("Failed to download file.")]
    Lost,
    #[error("{0} is too large (max 64 MB)")]
    TooLarge(String),
    #[error("File transfer incomplete: expected {expected} bytes, received {received}.")]
    Incomplete { expected: u64, received: u64 },
}

/// A file that the daemon hands out once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Granted {
    pub token: String,
    /// What the daemon calls it.
    pub name: Option<String>,
    pub size: Option<u64>,
}

/// The most that comes over the connection itself, which holds all of it in memory.
pub const MOST_CONNECTED: u32 = 64 * 1024 * 1024;

/// How to read a file over the connection itself. A large one may take long on a slow way.
#[must_use]
pub fn connected(file: &ReadFile) -> ReadFile {
    ReadFile {
        at_most: Some(MOST_CONNECTED),
        patience: None,
        unless: None,
        ..file.clone()
    }
}

/// The bytes, if all of them came. A daemon that can't send a file tells only its size.
pub fn complete(read: Read) -> Result<Vec<u8>, NotDownloaded> {
    let (about, bytes) = match read {
        Read::File(file) => (file.about, file.bytes),
        Read::Same(about) => (about, [].into()),
    };
    let received = bytes.len() as u64;
    if received != about.size {
        return Err(NotDownloaded::Incomplete {
            expected: about.size,
            received,
        });
    }
    Ok(bytes.to_vec())
}

pub fn request(file: &ReadFile) -> FileDownloadTokenRequest {
    FileDownloadTokenRequest {
        r#type: Default::default(),
        cwd: file.workspace.clone(),
        path: file.path.clone(),
        request_id: String::new(),
    }
}

pub fn granted(answer: &FileDownloadTokenResponsePayload) -> Result<Granted, NotDownloaded> {
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    match (filled(&answer.error), filled(&answer.token)) {
        (None, Some(token)) => Ok(Granted {
            token,
            name: answer.file_name.clone(),
            size: answer.size.map(super::whole),
        }),
        (error, _) => Err(NotDownloaded::Refused(error)),
    }
}

/// What a file may be called on any system. As in the original, but a name that leads to a folder
/// is no name.
#[must_use]
pub fn safe_name(name: &str) -> String {
    let name = name.trim();
    if matches!(name, "" | "." | "..") {
        return "download".into();
    }
    let mut safe = String::with_capacity(name.len());
    let mut was_bad = false;
    for letter in name.chars() {
        let is_bad = matches!(
            letter,
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
        );
        if !is_bad {
            safe.push(letter);
        } else if !was_bad {
            safe.push('_');
        }
        was_bad = is_bad;
    }
    safe
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_leads_to_no_other_folder() {
        for (name, safe) in [
            ("a.txt", "a.txt"),
            ("  ", "download"),
            ("..", "download"),
            ("../../a", ".._.._a"),
            ("a:\\*b?", "a_b_"),
        ] {
            assert_eq!(safe_name(name), safe, "{name}");
        }
    }

    #[test]
    fn the_daemon_says_why_there_is_no_file() {
        let answer = |token: Option<&str>, error: Option<&str>| FileDownloadTokenResponsePayload {
            cwd: "/repo".into(),
            path: "a".into(),
            token: token.map(Into::into),
            file_name: Some("a".into()),
            mime_type: None,
            size: None,
            error: error.map(Into::into),
            request_id: String::new(),
        };
        let why = |answer| granted(&answer).unwrap_err().to_string();
        assert!(granted(&answer(Some("t"), None)).is_ok());
        assert_eq!(why(answer(Some("t"), Some("Not a file"))), "Not a file");
        let nothing = "Failed to request download token.";
        assert_eq!(why(answer(None, None)), nothing);
        assert_eq!(why(answer(Some(""), None)), nothing);
    }
}
