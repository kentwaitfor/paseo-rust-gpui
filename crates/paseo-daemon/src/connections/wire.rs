//! How messages travel over a WebSocket, for clients that can take them in another form.
//!
//! A large message goes in chunks, so that the client sees that the connection still lives while it
//! comes. A message can also be compressed. Both have four bytes in front: a number that no other
//! kind of bytes begins with, the version, whether the message is text, and the flags.

use std::io::{self, Read};

use axum::body::Bytes;
use axum::extract::ws::Message;
use flate2::Compression;
use flate2::read::{DeflateDecoder, DeflateEncoder};
use paseo_protocol::WSHelloMessageCapabilities;

use super::pieces::Pieces;

/// The largest message, in either direction.
pub const LARGEST: usize = 100 * 1024 * 1024;
/// The largest frame that goes out.
const FRAME: usize = 512 * 1024;
/// The same for a client behind a relay. Encrypted it is as large as what a relay takes, 32 MiB.
const RELAY_FRAME: usize = 25_156_584;
/// Smaller messages are not worth compressing.
const WORTHWHILE: usize = 1024;
/// More than this is compressed apart, so that it does not hold up others.
const LONG_WORK: usize = 256 * 1024;

/// Nearly as small as level 6, in less than half the time.
const LEVEL: Compression = Compression::new(4);

const CODEC: &str = "deflate-raw";

const MARK: u8 = 0x31;
const VERSION: u8 = 1;
const HEADER: usize = 4;
const TEXT: u8 = 0;
const BINARY: u8 = 1;
const START: u8 = 1;
const END: u8 = 2;
const COMPRESSED: u8 = 4;

/// The client broke the rules of the wire.
#[derive(Debug, PartialEq, Eq)]
pub struct Malformed;

/// What a client can take.
#[derive(Debug, Clone, Copy, Default)]
pub struct Wire {
    chunks: bool,
    compressed: bool,
    over_relay: bool,
}

impl Wire {
    pub fn new(able: Option<&WSHelloMessageCapabilities>) -> Self {
        let chunks = able.and_then(|able| able.extra.get("binary_chunking_v1"));
        let codecs = able.and_then(|able| able.frame_codecs.as_ref());
        Self {
            chunks: chunks == Some(&serde_json::Value::Bool(true)),
            compressed: codecs.is_some_and(|codecs| codecs.iter().any(|codec| codec == CODEC)),
            over_relay: false,
        }
    }

    pub fn over_relay(self) -> Self {
        Self {
            over_relay: true,
            ..self
        }
    }

    /// Brings a message into the form that suits its size.
    pub async fn pack(self, message: Message) -> Result<Parcel, axum::Error> {
        let (kind, bytes) = match &message {
            Message::Text(text) => (TEXT, Bytes::from(text.clone())),
            Message::Binary(bytes) => (BINARY, bytes.clone()),
            _ => return Ok(Parcel::whole(message)),
        };
        let frame = if self.over_relay { RELAY_FRAME } else { FRAME };
        if self.compressed && bytes.len() >= WORTHWHILE {
            let small = apart(bytes.clone(), |bytes| compress(&bytes)).await;
            let small = small.map_err(axum::Error::new)?;
            if small.len() + HEADER < bytes.len() {
                let largest = if self.chunks { frame } else { usize::MAX };
                return Ok(Parcel::chunks(small.into(), kind, COMPRESSED, largest));
            }
        }
        if self.chunks && bytes.len() > frame {
            return Ok(Parcel::chunks(bytes, kind, 0, frame));
        }
        Ok(Parcel::whole(message))
    }

    /// The same for a text that can be long, without a copy of all of it if the client takes chunks.
    pub async fn pack_page(self, page: Pieces) -> Result<Parcel, axum::Error> {
        if !self.chunks || page.len() <= FRAME {
            let text = String::from_utf8(page.whole()).map_err(axum::Error::new)?;
            return self.pack(Message::Text(text.into())).await;
        }
        let page = if self.compressed {
            let work = move || compress_page(page);
            match tokio::task::spawn_blocking(work).await {
                Ok(Ok(small)) => {
                    let left = small.iter().map(Vec::len).sum();
                    let small = small
                        .into_iter()
                        .map(|frame| Ok(Message::Binary(frame.into())));
                    return Ok(Parcel {
                        is_chunked: small.len() > 1,
                        left,
                        frames: Box::new(small),
                    });
                }
                Ok(Err(page)) => page,
                Err(error) => return Err(axum::Error::new(error)),
            }
        } else {
            page
        };
        let left = page.len();
        let frames = frames(page.into_reader(), TEXT, 0);
        Ok(Parcel {
            is_chunked: true,
            left,
            frames: Box::new(frames.map(|frame| Ok(Message::Binary(frame?.into())))),
        })
    }

    #[cfg(test)]
    pub fn in_chunks() -> Self {
        Self {
            chunks: true,
            ..Self::default()
        }
    }
}

/// A message in the form in which it goes out, as an iterator over its frames.
pub struct Parcel {
    frames: Box<dyn Iterator<Item = io::Result<Message>> + Send>,
    /// How many bytes are left, about. The headers of the chunks may not count.
    left: usize,
    is_chunked: bool,
}

impl Parcel {
    fn whole(message: Message) -> Self {
        Self {
            left: size(&message),
            is_chunked: false,
            frames: Box::new(std::iter::once(Ok(message))),
        }
    }

    fn chunks(bytes: Bytes, kind: u8, flags: u8, largest: usize) -> Self {
        let most = largest - HEADER;
        let length = bytes.len();
        let frames = (0..length).step_by(most).map(move |start| {
            let end = length.min(start.saturating_add(most));
            let first = if start == 0 { START } else { 0 };
            let last = if end == length { END } else { 0 };
            let mut frame = Vec::with_capacity(HEADER + end - start);
            frame.extend([MARK, VERSION, kind, flags | first | last]);
            frame.extend(&bytes[start..end]);
            Ok(Message::Binary(frame.into()))
        });
        Self {
            left: length,
            is_chunked: length > most,
            frames: Box::new(frames),
        }
    }

    pub fn len(&self) -> usize {
        self.left
    }

    /// Whether it goes out in several frames.
    pub fn is_chunked(&self) -> bool {
        self.is_chunked
    }
}

impl Iterator for Parcel {
    type Item = io::Result<Message>;

    fn next(&mut self) -> Option<Self::Item> {
        let frame = self.frames.next()?;
        if let Ok(frame) = &frame {
            self.left = self.left.saturating_sub(size(frame));
        }
        Some(frame)
    }
}

fn size(message: &Message) -> usize {
    match message {
        Message::Text(text) => text.len(),
        Message::Binary(bytes) | Message::Ping(bytes) | Message::Pong(bytes) => bytes.len(),
        Message::Close(_) => 0,
    }
}

/// The frames of a compressed page, or the page if it does not get smaller.
fn compress_page(page: Pieces) -> Result<Vec<Vec<u8>>, Pieces> {
    let small = DeflateEncoder::new(page.reader(), LEVEL);
    let small: io::Result<Vec<_>> = frames(small, TEXT, COMPRESSED).collect();
    match small {
        Ok(small) => {
            let sizes = small.iter().map(|frame| frame.len() - HEADER);
            if sizes.sum::<usize>() + HEADER < page.len() {
                return Ok(small);
            }
        }
        Err(error) => tracing::error!(%error, "a page cannot be compressed"),
    }
    Err(page)
}

/// Bytes in frames of this form, each with its header. Each one is made when it is asked for.
fn frames(mut bytes: impl Read, kind: u8, flags: u8) -> impl Iterator<Item = io::Result<Vec<u8>>> {
    let mut read = move || {
        let mut frame = Vec::with_capacity(FRAME);
        frame.extend([MARK, VERSION, kind, flags]);
        let most = (FRAME - HEADER) as u64;
        let count = bytes.by_ref().take(most).read_to_end(&mut frame)?;
        Ok((count > 0).then_some(frame))
    };
    // The last frame says that it is the last, so one is read ahead.
    let mut next = read();
    let mut place = START;
    std::iter::from_fn(move || {
        let mut frame = match std::mem::replace(&mut next, Ok(None)).transpose()? {
            Ok(frame) => frame,
            Err(error) => return Some(Err(error)),
        };
        next = read();
        if matches!(next, Ok(None)) {
            place |= END;
        }
        frame[HEADER - 1] |= std::mem::take(&mut place);
        Some(Ok(frame))
    })
}

/// Puts the client's messages together again.
#[derive(Default)]
pub struct Incoming {
    wire: Wire,
    begun: Option<Begun>,
}

struct Begun {
    kind: u8,
    compressed: bool,
    bytes: Vec<u8>,
}

impl Incoming {
    pub fn new(wire: Wire) -> Self {
        Self { wire, begun: None }
    }

    /// Takes a frame. `None` if there is more to come.
    pub async fn take(&mut self, frame: Message) -> Result<Option<Message>, Malformed> {
        let bytes = match frame {
            Message::Binary(bytes) if bytes.first() == Some(&MARK) => bytes,
            Message::Text(_) | Message::Binary(_) if self.begun.is_some() => return Err(Malformed),
            other => return Ok(Some(other)),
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
            || (compressed && !self.wire.compressed)
            || (!whole && !self.wire.chunks)
            || starts == self.begun.is_some()
        {
            return Err(Malformed);
        }
        let begun = self.begun.get_or_insert_with(|| Begun {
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
            return Ok(None);
        }
        let mut bytes = self
            .begun
            .take()
            .map(|begun| begun.bytes)
            .unwrap_or_default();
        if compressed {
            // Few bytes can become many, so their number does not tell how long this takes.
            let larger = tokio::task::spawn_blocking(move || expand(&bytes, LARGEST)).await;
            bytes = larger.map_err(|_| Malformed)??;
        }
        Ok(Some(if kind == TEXT {
            let text = String::from_utf8(bytes).map_err(|_| Malformed)?;
            Message::Text(text.into())
        } else {
            Message::Binary(bytes.into())
        }))
    }
}

/// Works on many bytes where that does not hold up others.
async fn apart(
    bytes: Bytes,
    work: impl FnOnce(Bytes) -> io::Result<Vec<u8>> + Send + 'static,
) -> io::Result<Vec<u8>> {
    if bytes.len() <= LONG_WORK {
        return work(bytes);
    }
    let done = tokio::task::spawn_blocking(move || work(bytes)).await;
    done.map_err(io::Error::other)?
}

fn compress(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut small = Vec::new();
    DeflateEncoder::new(bytes, LEVEL).read_to_end(&mut small)?;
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

    const ALL: Wire = Wire {
        chunks: true,
        compressed: true,
        over_relay: false,
    };
    const CHUNKS: Wire = Wire {
        chunks: true,
        compressed: false,
        over_relay: false,
    };

    async fn sent(wire: Wire, message: Message) -> Vec<Message> {
        all_of(wire.pack(message).await.unwrap())
    }

    fn all_of(parcel: Parcel) -> Vec<Message> {
        parcel.map(Result::unwrap).collect()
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

    #[tokio::test]
    async fn every_message_arrives_as_it_was() {
        for wire in [Wire::default(), CHUNKS, ALL] {
            for message in [
                Message::Text("small".into()),
                Message::Text("é".repeat(600_000).into()),
                Message::Binary(noise(2 * FRAME).into()),
            ] {
                let frames = sent(wire, message.clone()).await;
                let mut incoming = Incoming::new(wire);
                let mut arrived = vec![];
                for frame in frames {
                    let size = frame.clone().into_data().len();
                    assert!(size <= FRAME || !wire.chunks);
                    arrived.extend(incoming.take(frame).await.unwrap());
                }
                assert!(arrived == [message]);
            }
        }
    }

    #[tokio::test]
    async fn a_page_is_sent_like_any_other_text() {
        let noisy: String = noise(2 * FRAME)
            .iter()
            .map(|&byte| char::from(byte))
            .collect();
        let edge = "a".repeat(2 * (FRAME - HEADER));
        for wire in [Wire::default(), CHUNKS, ALL] {
            for text in ["small", &"é".repeat(600_000), &noisy, &edge] {
                let mut page = Pieces::default();
                page.push(text);
                let frames = all_of(wire.pack_page(page).await.unwrap());
                let expected = sent(wire, Message::Text(text.into())).await;
                assert!(frames == expected);
            }
        }
    }

    #[tokio::test]
    async fn only_what_gets_smaller_is_compressed() {
        let frames = sent(ALL, Message::Text("a".repeat(WORTHWHILE).into())).await;
        assert_eq!(frames[0].clone().into_data()[..4], [0x31, 1, 0, 7]);
        let random = Message::Binary(noise(WORTHWHILE).into());
        assert_eq!(sent(ALL, random.clone()).await, [random]);
    }

    #[tokio::test]
    async fn broken_frames_are_refused() {
        let text = Message::Text("t".into());
        let frame = |bytes: &[u8]| Message::Binary(bytes.to_vec().into());
        for (wire, frames) in [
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
            (ALL, vec![frame(&[0x31, 1, 0, 3, 0xff])]),
            (ALL, vec![frame(&[0x31, 1, 0, 7, 0xff])]),
            (CHUNKS, vec![frame(&[0x31, 1, 0, 7, 3, 0])]),
            (Wire::default(), vec![frame(&[0x31, 1, 0, 3, 65])]),
        ] {
            let mut incoming = Incoming::new(wire);
            let mut last = Ok(None);
            for frame in frames.clone() {
                last = incoming.take(frame).await;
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
