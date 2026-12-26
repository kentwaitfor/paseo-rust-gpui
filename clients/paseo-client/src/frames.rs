//! How messages travel over the WebSocket: whole, in chunks, or compressed.
//!
//! Chunks and compressed messages have four bytes in front: a number that no other kind of bytes
//! begins with, the version, whether the message is text, and the flags.

use std::io::{self, Read};

use flate2::Compression;
use flate2::read::{DeflateDecoder, DeflateEncoder};
use paseo_relay::longest_sealed_in;

use crate::address::Address;

/// The largest message, in either direction. The daemon closes the connection on a larger one.
pub const LARGEST: usize = 100 * 1024 * 1024;
/// The largest frame that goes out.
const FRAME: usize = 32 * 1024 * 1024;
/// Smaller messages are not worth compressing.
const WORTHWHILE: usize = 1024;

/// The only way to compress that both sides know.
pub const CODEC: &str = "deflate-raw";

const MARK: u8 = 0x31;
const VERSION: u8 = 1;
const HEADER: usize = 4;
const TEXT: u8 = 0;
const BINARY: u8 = 1;
const START: u8 = 1;
const END: u8 = 2;
const COMPRESSED: u8 = 4;

/// What a WebSocket carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Text(String),
    Binary(Vec<u8>),
}

impl Frame {
    fn as_bytes(&self) -> (u8, &[u8]) {
        match self {
            Self::Text(text) => (TEXT, text.as_bytes()),
            Self::Binary(bytes) => (BINARY, bytes),
        }
    }
}

/// The daemon broke the rules of the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Invalid frame transport")]
pub struct Malformed;

/// The message cannot go in one frame, and the daemon takes no chunks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLarge {
    /// How many bytes it has.
    pub size: usize,
    pub largest: usize,
}

/// How much the way to the daemon takes at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    /// A frame when a message goes in chunks.
    pub frame: usize,
    /// A frame that is a whole message.
    pub whole: usize,
}

impl Limits {
    pub fn of(address: &Address) -> Self {
        let relayed = longest_sealed_in(paseo_relay::LARGEST);
        match address.relayed_to() {
            Some(_) => Self {
                frame: relayed,
                whole: relayed,
            },
            None => Self::default(),
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            frame: FRAME,
            whole: LARGEST,
        }
    }
}

/// What both sides of this connection can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Agreed {
    pub chunks: bool,
    pub compressed: bool,
}

/// Both directions of one connection. Until the daemon says what it can take, all goes whole.
#[derive(Debug, Default)]
pub(crate) struct Wire {
    pub agreed: Agreed,
    limits: Limits,
    begun: Option<Begun>,
}

#[derive(Debug)]
struct Begun {
    kind: u8,
    compressed: bool,
    bytes: Vec<u8>,
}

impl Wire {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }

    /// Puts a message in the frames that suit its size.
    pub fn pack(&self, message: Frame) -> Result<Vec<Frame>, TooLarge> {
        pack(self.agreed, message, self.limits)
    }

    /// Takes a frame. `None` if there is more to come.
    pub fn take(&mut self, frame: Frame) -> Result<Option<Frame>, Malformed> {
        let bytes = match frame {
            Frame::Binary(bytes) if bytes.first() == Some(&MARK) => bytes,
            _ if self.begun.is_some() => return Err(Malformed),
            whole => return Ok(Some(whole)),
        };
        let Some((&[_, VERSION, kind @ (TEXT | BINARY), flags], piece)) =
            bytes.split_first_chunk::<HEADER>()
        else {
            return Err(Malformed);
        };
        let has = |flag| flags & flag != 0;
        let (starts, ends, compressed) = (has(START), has(END), has(COMPRESSED));
        let whole = starts && ends && compressed;
        if piece.is_empty()
            || flags & !(START | END | COMPRESSED) != 0
            || (compressed && !self.agreed.compressed)
            || (!whole && !self.agreed.chunks)
            || starts == self.begun.is_some()
        {
            return Err(Malformed);
        }
        let mut begun = self.begun.take().unwrap_or(Begun {
            kind,
            compressed,
            bytes: vec![],
        });
        if (begun.kind, begun.compressed) != (kind, compressed)
            || begun.bytes.len() + piece.len() > LARGEST
        {
            return Err(Malformed);
        }
        begun.bytes.extend(piece);
        if !ends {
            self.begun = Some(begun);
            return Ok(None);
        }
        let bytes = if compressed {
            expand(&begun.bytes, LARGEST)?
        } else {
            begun.bytes
        };
        Ok(Some(if kind == TEXT {
            Frame::Text(String::from_utf8(bytes).map_err(|_| Malformed)?)
        } else {
            Frame::Binary(bytes)
        }))
    }
}

fn pack(agreed: Agreed, message: Frame, limits: Limits) -> Result<Vec<Frame>, TooLarge> {
    let (kind, bytes) = message.as_bytes();
    if bytes.len() > LARGEST {
        return Err(TooLarge {
            size: bytes.len(),
            largest: LARGEST,
        });
    }
    let largest = if agreed.chunks {
        limits.frame
    } else {
        usize::MAX
    };
    if agreed.compressed && bytes.len() >= WORTHWHILE {
        // Writing to memory does not fail. If it did, the message could still go as it is.
        let small = compress(bytes).ok();
        if let Some(small) = small.filter(|small| small.len() + HEADER < bytes.len()) {
            return Ok(chunks(&small, kind, COMPRESSED, largest));
        }
    }
    if bytes.len() > largest {
        return Ok(chunks(bytes, kind, 0, largest));
    }
    if bytes.len() > limits.whole {
        return Err(TooLarge {
            size: bytes.len(),
            largest: limits.whole,
        });
    }
    Ok(vec![message])
}

fn chunks(bytes: &[u8], kind: u8, flags: u8, largest: usize) -> Vec<Frame> {
    let mut pieces = bytes.chunks(largest - HEADER).peekable();
    let mut place = START;
    let mut frames = vec![];
    while let Some(piece) = pieces.next() {
        if pieces.peek().is_none() {
            place |= END;
        }
        let mut frame = Vec::with_capacity(HEADER + piece.len());
        frame.extend([MARK, VERSION, kind, flags | place]);
        frame.extend(piece);
        frames.push(Frame::Binary(frame));
        place = 0;
    }
    frames
}

fn compress(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut small = Vec::new();
    // Level 4 is nearly as small as 6, in less than half the time.
    DeflateEncoder::new(bytes, Compression::new(4)).read_to_end(&mut small)?;
    Ok(small)
}

/// Fails if the bytes are not whole, or if they become more than `largest`.
fn expand(bytes: &[u8], largest: usize) -> Result<Vec<u8>, Malformed> {
    let mut all = Vec::new();
    // One byte more than allowed shows that it is too much.
    let mut some = DeflateDecoder::new(bytes).take(largest as u64 + 1);
    some.read_to_end(&mut all).map_err(|_| Malformed)?;
    if all.len() > largest {
        return Err(Malformed);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTHING: Agreed = Agreed {
        chunks: false,
        compressed: false,
    };
    const CHUNKS: Agreed = Agreed {
        chunks: true,
        compressed: false,
    };
    const ALL: Agreed = Agreed {
        chunks: true,
        compressed: true,
    };

    fn wire(agreed: Agreed) -> Wire {
        Wire {
            agreed,
            ..Wire::default()
        }
    }

    /// Different everywhere, so that it does not get smaller.
    fn noise(length: usize) -> Vec<u8> {
        let mut state = 1_u32;
        let next = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) as u8
        };
        std::iter::repeat_with(next).take(length).collect()
    }

    #[test]
    fn every_message_arrives_as_it_was() {
        const SMALL: usize = 1000;
        let limits = Limits {
            frame: SMALL,
            ..Limits::default()
        };
        for agreed in [NOTHING, CHUNKS, ALL] {
            for message in [
                Frame::Text("small".into()),
                Frame::Text("é".repeat(60_000)),
                Frame::Binary(noise(5 * SMALL)),
            ] {
                let mut incoming = wire(agreed);
                let mut arrived = vec![];
                for frame in pack(agreed, message.clone(), limits).unwrap() {
                    assert!(frame.as_bytes().1.len() <= SMALL || !agreed.chunks);
                    arrived.extend(incoming.take(frame).unwrap());
                }
                assert!(arrived == [message]);
            }
        }
    }

    #[test]
    fn only_what_gets_smaller_is_compressed() {
        let all = wire(ALL);
        let sent = all.pack(Frame::Text("a".repeat(WORTHWHILE))).unwrap();
        assert_eq!(sent[0].as_bytes().1[..4], [0x31, 1, 0, 7]);
        for whole in [
            Frame::Text("a".repeat(WORTHWHILE - 1)),
            Frame::Binary(noise(WORTHWHILE)),
        ] {
            assert_eq!(all.pack(whole.clone()), Ok(vec![whole]));
        }
    }

    #[test]
    fn a_message_that_the_daemon_would_refuse_is_not_sent() {
        let size = LARGEST + 1;
        let sent = wire(ALL).pack(Frame::Binary(vec![0; size]));
        let largest = LARGEST;
        assert_eq!(sent, Err(TooLarge { size, largest }));
    }

    #[test]
    fn a_relay_takes_less() {
        let key = paseo_relay::PublicKey::read(&format!("{}=", "A".repeat(43))).unwrap();
        let address = Address::at_relay("relay.example:1", true, "s", key).unwrap();
        let limits = Limits::of(&address);
        let size = limits.whole + 1;
        let message = Frame::Binary(vec![0; size]);
        let largest = limits.whole;
        let too_large = Err(TooLarge { size, largest });
        assert_eq!(pack(NOTHING, message.clone(), limits), too_large);
        let frames = pack(CHUNKS, message, limits).unwrap();
        assert!(frames.iter().all(|it| it.as_bytes().1.len() <= largest));
        assert_eq!(frames.len(), 2);
    }

    #[test]
    fn broken_frames_are_refused() {
        let text = Frame::Text("t".into());
        let frame = |bytes: &[u8]| Frame::Binary(bytes.to_vec());
        for (agreed, frames) in [
            (ALL, vec![frame(&[0x31, 2, 0, 3, 65])]),
            (ALL, vec![frame(&[0x31, 1, 0, 3])]),
            (ALL, vec![frame(&[0x31, 1, 2, 3, 65])]),
            (ALL, vec![frame(&[0x31, 1, 0, 11, 65])]),
            (ALL, vec![frame(&[0x31, 1, 0, 2, 65])]),
            (ALL, vec![frame(&[0x31, 1, 0, 1, 65]), text]),
            (
                ALL,
                vec![frame(&[0x31, 1, 0, 1, 65]), frame(&[0x31, 1, 1, 2, 65])],
            ),
            (
                ALL,
                vec![frame(&[0x31, 1, 0, 1, 65]), frame(&[0x31, 1, 0, 6, 65])],
            ),
            (ALL, vec![frame(&[0x31, 1, 0, 3, 0xff])]),
            (ALL, vec![frame(&[0x31, 1, 0, 7, 0xff])]),
            (CHUNKS, vec![frame(&[0x31, 1, 0, 7, 3, 0])]),
            (NOTHING, vec![frame(&[0x31, 1, 0, 3, 65])]),
        ] {
            let mut incoming = wire(agreed);
            let mut last = Ok(None);
            for frame in frames.clone() {
                last = incoming.take(frame);
            }
            assert_eq!(last, Err(Malformed), "{frames:?}");
        }
    }

    #[test]
    fn too_much_or_too_little_is_refused() {
        let small = compress(&vec![0; 100_000]).unwrap();
        assert_eq!(expand(&small, 100_000).map(|all| all.len()), Ok(100_000));
        assert_eq!(expand(&small, 99_999), Err(Malformed));
        assert_eq!(expand(&small[..small.len() - 1], 100_000), Err(Malformed));
    }
}
