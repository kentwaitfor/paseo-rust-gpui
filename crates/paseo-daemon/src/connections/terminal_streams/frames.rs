//! What terminals show and what is typed into them goes beside the messages as bytes. Each frame
//! names the stream it belongs to.

use paseo_screen::Size;
use serde::Deserialize;
use serde_json::json;

use crate::terminals::Intent;

const OUTPUT: u8 = 1;
const INPUT: u8 = 2;
const RESIZE: u8 = 3;
const RESTORE: u8 = 5;
const REPLAY_BEGIN: u8 = 6;
const REPLAY_DATA: u8 = 7;
const REPLAY_END: u8 = 8;

/// The number of a stream on its connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot(pub u8);

/// What the daemon sends.
#[derive(Debug, Clone, Copy)]
pub enum Frame<'a> {
    Output(&'a [u8]),
    /// The whole screen, for clients that do not know pieces.
    Restore(&'a [u8]),
    /// The screen follows in pieces.
    ReplayBegin {
        size: Size,
        history: usize,
    },
    ReplayData(&'a [u8]),
    ReplayEnd,
}

/// What a client sends.
#[derive(Debug, PartialEq, Eq)]
pub enum Received {
    Input(String),
    Resize(Size, Intent),
    /// It means nothing to a daemon.
    Other,
}

impl Frame<'_> {
    pub fn write(self, slot: Slot) -> Vec<u8> {
        let facts;
        let (kind, body): (u8, &[u8]) = match self {
            Self::Output(bytes) => (OUTPUT, bytes),
            Self::Restore(bytes) => (RESTORE, bytes),
            Self::ReplayBegin { size, history } => {
                let begin = json!({
                    "rows": size.rows(),
                    "cols": size.columns(),
                    "retainedHistoryLines": history,
                });
                facts = begin.to_string().into_bytes();
                (REPLAY_BEGIN, &facts)
            }
            Self::ReplayData(bytes) => (REPLAY_DATA, bytes),
            Self::ReplayEnd => (REPLAY_END, &[]),
        };
        [&[kind, slot.0], body].concat()
    }
}

#[derive(Deserialize)]
struct Resize {
    rows: f64,
    cols: f64,
    intent: Option<Meant>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Meant {
    Claim,
    Update,
}

/// `None` if the bytes are not about a terminal.
pub fn read(bytes: &[u8]) -> Option<(Slot, Received)> {
    let (&[kind, slot], body) = bytes.split_first_chunk()?;
    let received = match kind {
        INPUT if !body.is_empty() => Received::Input(String::from_utf8_lossy(body).into_owned()),
        RESIZE => resize(body).unwrap_or(Received::Other),
        OUTPUT..=REPLAY_END => Received::Other,
        _ => return None,
    };
    Some((Slot(slot), received))
}

fn resize(body: &[u8]) -> Option<Received> {
    let resize: Resize = serde_json::from_slice(body).ok()?;
    let is_count = |number: f64| number.fract() == 0.0 && number > 0.0;
    if !is_count(resize.rows) || !is_count(resize.cols) {
        return None;
    }
    let intent = match resize.intent {
        // Older clients do not say it.
        Some(Meant::Claim) | None => Intent::Claim,
        Some(Meant::Update) => Intent::Update,
    };
    Some(Received::Resize(size(resize.cols, resize.rows), intent))
}

/// No terminal can be larger than what fits here.
pub fn size(columns: f64, rows: f64) -> Size {
    Size::new(columns as u16, rows as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_look_as_in_paseo() {
        assert_eq!(Frame::Output(b"ab").write(Slot(7)), b"\x01\x07ab");
        assert_eq!(Frame::Restore(b"").write(Slot(0)), b"\x05\x00");
        assert_eq!(Frame::ReplayData(b"x").write(Slot(255)), b"\x07\xffx");
        assert_eq!(Frame::ReplayEnd.write(Slot(1)), b"\x08\x01");
        let begin = Frame::ReplayBegin {
            size: Size::new(80, 24),
            history: 3,
        };
        let begin = begin.write(Slot(1));
        assert_eq!(begin[..2], [6, 1]);
        let facts: serde_json::Value = serde_json::from_slice(&begin[2..]).unwrap();
        let expected = json!({"rows": 24, "cols": 80, "retainedHistoryLines": 3});
        assert_eq!(facts, expected);
    }

    #[test]
    fn a_client_types_and_resizes() {
        let slot = Slot(9);
        let text = |text: &str| Some((slot, Received::Input(text.into())));
        assert_eq!(read(b"\x02\x09ls\r"), text("ls\r"));
        assert_eq!(read(b"\x02\x09\xff"), text("\u{fffd}"));
        let resize = |json: &str| {
            let frame = [b"\x03\x09", json.as_bytes()].concat();
            read(&frame).map(|(_, received)| received)
        };
        for (json, intent) in [
            (r#"{"rows":3,"cols":70000}"#, Intent::Claim),
            (r#"{"rows":3,"cols":70000,"intent":"claim"}"#, Intent::Claim),
            (
                r#"{"rows":3.0,"cols":70000,"intent":"update"}"#,
                Intent::Update,
            ),
        ] {
            let expected = Received::Resize(Size::new(u16::MAX, 3), intent);
            assert_eq!(resize(json), Some(expected));
        }
        for json in [
            "",
            "{}",
            r#"{"rows":0,"cols":80}"#,
            r#"{"rows":1.5,"cols":80}"#,
            r#"{"rows":3,"cols":80,"intent":"other"}"#,
        ] {
            assert_eq!(resize(json), Some(Received::Other), "{json}");
        }
    }

    #[test]
    fn other_bytes_are_not_about_a_terminal() {
        for bytes in [&b""[..], b"\x02", b"\x00\x01a", b"\x09\x01a", b"\x11\x02r1"] {
            assert_eq!(read(bytes), None);
        }
        for bytes in [&b"\x02\x01"[..], b"\x01\x01a", b"\x04\x01{}", b"\x08\x01"] {
            assert_eq!(read(bytes), Some((Slot(1), Received::Other)));
        }
    }
}
