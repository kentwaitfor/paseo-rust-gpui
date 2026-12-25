//! What the daemon says about the screen, as bytes.

use serde_json::Value;

use crate::size::Size;

/// The number under which the daemon sends one terminal over one connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Slot(u8);

impl Slot {
    /// `None` if it is not a number that fits in a frame.
    pub fn new(slot: i64) -> Option<Self> {
        u8::try_from(slot).ok().map(Self)
    }
}

/// Output is what programs wrote. A replay has everything that brings an empty terminal to where
/// the daemon's is, and it can come again at any time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event<'a> {
    Output(&'a [u8]),
    /// Empty the terminal and give it this size until the replay ends. Daemons before 0.15 do not
    /// say the size.
    ReplayBegins(Option<Size>),
    /// Nothing in here is to be answered.
    Replay(&'a [u8]),
    ReplayEnds,
}

const OUTPUT: u8 = 1;
const RESTORE: u8 = 5;
const REPLAY_BEGIN: u8 = 6;
const REPLAY_DATA: u8 = 7;
const REPLAY_END: u8 = 8;

/// Reads a frame. There are no events if it is not about a terminal, or if it is broken.
pub fn read(frame: &[u8]) -> Option<(Slot, Vec<Event<'_>>)> {
    let &[kind, slot, ref bytes @ ..] = frame else {
        return None;
    };
    let events = match kind {
        OUTPUT => vec![Event::Output(bytes)],
        RESTORE => vec![
            Event::ReplayBegins(None),
            Event::Replay(bytes),
            Event::ReplayEnds,
        ],
        REPLAY_BEGIN => vec![Event::ReplayBegins(Some(size(bytes)?))],
        REPLAY_DATA => vec![Event::Replay(bytes)],
        REPLAY_END => vec![Event::ReplayEnds],
        _ => return None,
    };
    Some((Slot(slot), events))
}

fn size(json: &[u8]) -> Option<Size> {
    let json: Value = serde_json::from_slice(json).ok()?;
    // Paseo refuses a replay without it, though it does not use it.
    json["retainedHistoryLines"].as_u64()?;
    let number = |key: &str| json[key].as_u64()?.try_into().ok();
    Size::new(number("rows")?, number("cols")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(kind: u8, bytes: &[u8]) -> Vec<u8> {
        [&[kind, 3], bytes].concat()
    }

    #[test]
    fn a_replay_begins_with_the_size() {
        let begin = br#"{"rows":24,"cols":80,"retainedHistoryLines":0}"#;
        let expected = vec![Event::ReplayBegins(Size::new(24, 80))];
        assert_eq!(read(&frame(6, begin)), Some((Slot(3), expected)));
        for broken in [
            &br#"{"rows":0,"cols":80,"retainedHistoryLines":0}"#[..],
            br#"{"rows":24,"cols":80}"#,
            b"{",
        ] {
            assert_eq!(read(&frame(6, broken)), None);
        }
    }

    #[test]
    fn a_restore_is_a_whole_replay() {
        let restore = frame(5, b"text");
        let (_, events) = read(&restore).unwrap();
        let expected = [
            Event::ReplayBegins(None),
            Event::Replay(b"text"),
            Event::ReplayEnds,
        ];
        assert_eq!(events, expected);
    }

    #[test]
    fn other_frames_are_not_for_a_terminal() {
        for other in [&[][..], &[1], &[4, 0, b'{'], &[0x31, 1, 0, 3]] {
            assert_eq!(read(other), None);
        }
    }
}
