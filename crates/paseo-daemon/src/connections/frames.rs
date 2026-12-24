//! Pieces of files, which go beside the messages as bytes. Each names the request it belongs to.

use serde::{Deserialize, Serialize};

const BEGIN: u8 = 0x10;
const CHUNK: u8 = 0x11;
const END: u8 = 0x12;

#[derive(Debug, PartialEq)]
pub enum Part<'a> {
    Begin(Begin),
    Chunk(&'a [u8]),
    End,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Begin {
    pub mime: String,
    pub size: u64,
    pub encoding: Encoding,
    pub modified_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum Encoding {
    #[serde(rename = "utf-8")]
    Text,
    #[serde(rename = "binary")]
    Binary,
}

/// `None` if the name of the request or the facts are too long for a frame.
pub fn write(request: &str, part: &Part) -> Option<Vec<u8>> {
    let length = u8::try_from(request.len()).ok().filter(|&one| one > 0)?;
    let facts;
    let (kind, body): (u8, &[u8]) = match part {
        Part::Begin(begin) => {
            let json = serde_json::to_vec(begin).ok()?;
            let length = u16::try_from(json.len()).ok()?.to_be_bytes();
            facts = [&length[..], &json].concat();
            (BEGIN, &facts)
        }
        Part::Chunk(bytes) => (CHUNK, bytes),
        Part::End => (END, &[]),
    };
    Some([&[kind, length], request.as_bytes(), body].concat())
}

/// The request and the part. `None` if this is no piece of a file.
pub fn read(frame: &[u8]) -> Option<(String, Part<'_>)> {
    let (&[kind, length], rest) = frame.split_first_chunk()?;
    let (request, body) = rest.split_at_checked(length.into())?;
    let part = match kind {
        BEGIN => {
            let (length, facts) = body.split_first_chunk()?;
            if usize::from(u16::from_be_bytes(*length)) != facts.len() {
                return None;
            }
            Part::Begin(serde_json::from_slice(facts).ok()?)
        }
        CHUNK => Part::Chunk(body),
        END if body.is_empty() => Part::End,
        _ => return None,
    };
    let request = String::from_utf8_lossy(request).into_owned();
    (!request.is_empty()).then_some((request, part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_names_its_request() {
        let begin = Begin {
            mime: "image/png".into(),
            size: 3,
            encoding: Encoding::Binary,
            modified_at: "2026-01-01T00:00:00.000Z".into(),
            revision: None,
        };
        let bytes = write("r1", &Part::Begin(begin)).unwrap();
        assert_eq!(&bytes[..4], [0x10, 2, b'r', b'1']);
        assert_eq!(usize::from(bytes[5]), bytes.len() - 6);
        let (request, part) = read(&bytes).unwrap();
        assert_eq!(request, "r1");
        assert!(matches!(part, Part::Begin(begin) if begin.mime == "image/png"));

        assert_eq!(write("r1", &Part::Chunk(b"ab")).unwrap(), b"\x11\x02r1ab");
        assert_eq!(read(b"\x12\x02r1"), Some(("r1".into(), Part::End)));
    }

    #[test]
    fn other_bytes_are_no_frame() {
        for bytes in [
            &b""[..],
            b"\x11",
            b"\x01\x02r1",
            b"\x11\x00ab",
            b"\x11\x09ab",
        ] {
            assert_eq!(read(bytes), None);
        }
        assert_eq!(read(b"\x12\x02r1more"), None);
        assert_eq!(read(b"\x10\x02r1\x00\x05{}"), None);
        assert!(write(&"r".repeat(256), &Part::End).is_none());
    }
}
