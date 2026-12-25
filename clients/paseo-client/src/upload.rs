//! Files on their way to the daemon. [`files`](crate::files) has the other way.
//!
//! A file goes in pieces, so that everything else can pass it. The owner of the connection sends the
//! next piece whenever the socket has room for it.

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;

use serde::Serialize;

use crate::connection::QuestionId;

/// The largest file that the daemon takes.
pub const LARGEST_FILE: usize = 50 * 1024 * 1024;
const PIECE: usize = 128 * 1024;

pub(crate) const BEGIN: u8 = 0x10;
pub(crate) const MIDDLE: u8 = 0x11;
pub(crate) const END: u8 = 0x12;

/// Copies share the bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    /// The media type, such as `image/png`.
    pub mime: String,
    pub bytes: Arc<[u8]>,
}

impl fmt::Debug for File {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { name, mime, bytes } = self;
        write!(f, "File({name}, {mime}, {} bytes)", bytes.len())
    }
}

/// The daemon could not read a description this long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NameTooLong;

#[derive(Debug, Default)]
pub(crate) struct Uploads(VecDeque<Upload>);

#[derive(Debug)]
struct Upload {
    question: QuestionId,
    about: Vec<u8>,
    bytes: Arc<[u8]>,
    next: Next,
}

#[derive(Debug, Clone, Copy)]
enum Next {
    Begin,
    From(usize),
}

/// The next bytes to send.
pub(crate) struct Piece {
    pub bytes: Vec<u8>,
    pub is_last: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct About<'a> {
    mime: &'a str,
    size: usize,
    encoding: &'static str,
    modified_at: &'a str,
    file_name: &'a str,
}

/// What the daemon has to know of a file before it comes.
pub(crate) fn about(file: &File, modified_at: &str) -> Result<Vec<u8>, NameTooLong> {
    let about = About {
        mime: &file.mime,
        size: file.bytes.len(),
        encoding: "binary",
        modified_at,
        file_name: &file.name,
    };
    let about = serde_json::to_vec(&about).expect("text and a number are JSON");
    if about.len() > usize::from(u16::MAX) {
        return Err(NameTooLong);
    }
    Ok(about)
}

impl Uploads {
    pub fn add(&mut self, question: QuestionId, about: Vec<u8>, bytes: Arc<[u8]>) {
        self.0.push_back(Upload {
            question,
            about,
            bytes,
            next: Next::Begin,
        });
    }

    pub fn remove(&mut self, question: QuestionId) {
        self.0.retain(|one| one.question != question);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn questions(&self) -> impl Iterator<Item = QuestionId> {
        self.0.iter().map(|one| one.question)
    }

    /// The next piece of a file. `request` is the ID of its request. After the last piece, the file
    /// is gone from here.
    pub fn next(&mut self, question: QuestionId, request: &str) -> Option<Piece> {
        let index = self.0.iter().position(|one| one.question == question)?;
        let one = &mut self.0[index];
        let bytes = match one.next {
            Next::Begin => {
                let length = u16::try_from(one.about.len()).expect("checked before");
                let mut bytes = frame(BEGIN, request, &length.to_be_bytes());
                bytes.extend(&one.about);
                one.next = Next::From(0);
                bytes
            }
            Next::From(start) if start < one.bytes.len() => {
                let end = (start + PIECE).min(one.bytes.len());
                one.next = Next::From(end);
                frame(MIDDLE, request, &one.bytes[start..end])
            }
            Next::From(_) => {
                self.0.remove(index);
                return Some(Piece {
                    bytes: frame(END, request, &[]),
                    is_last: true,
                });
            }
        };
        Some(Piece {
            bytes,
            is_last: false,
        })
    }
}

fn frame(kind: u8, request: &str, content: &[u8]) -> Vec<u8> {
    let length = u8::try_from(request.len()).expect("request IDs are short");
    let mut bytes = Vec::with_capacity(2 + request.len() + content.len());
    bytes.extend([kind, length]);
    bytes.extend(request.as_bytes());
    bytes.extend(content);
    bytes
}
