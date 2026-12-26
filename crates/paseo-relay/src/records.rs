//! One message of the protocol in as many Noise messages as it needs. Each part says inside the
//! encryption what it belongs to, so the relay cannot join, split or shorten messages unnoticed.
//!
//! ```text
//! part   = length of the encrypted rest (2 bytes), encrypted rest
//! rest   = kind (1), first and last (1), length of the whole message (4), data
//! ```

use snow::TransportState;

use crate::Frame;
use crate::noise::{LONGEST, TAG};

const TEXT: u8 = 0;
const BINARY: u8 = 1;
const FIRST: u8 = 1;
const LAST: u8 = 2;
const HEAD: usize = 6;
const LENGTH: usize = 2;
/// The data in every part but the last.
const FULL: usize = LONGEST - TAG - HEAD;

/// Why a record is wrong, in Paseo's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Wrong(pub &'static str);

const INCOMPLETE: Wrong = Wrong("record truncated");

fn parts(length: usize) -> usize {
    length.div_ceil(FULL).max(1)
}

/// The length of a message once it is encrypted.
pub fn sealed_length(length: usize) -> usize {
    length + parts(length) * (LENGTH + HEAD + TAG)
}

/// The longest message that has at most this length once it is encrypted, also as base64.
pub fn longest_sealed_in(length: usize) -> usize {
    let room = length / 4 * 3;
    let mut fits = room;
    while fits > 0 && sealed_length(fits) > room {
        fits = room.saturating_sub(sealed_length(fits) - fits);
    }
    fits
}

pub fn seal(frame: &Frame, noise: &mut TransportState) -> Result<Vec<u8>, Wrong> {
    let data = frame.bytes();
    let whole = u32::try_from(data.len()).map_err(|_| Wrong("frame too large"))?;
    let count = parts(data.len());
    let mut sealed = vec![0; sealed_length(data.len())];
    let mut rest = &mut sealed[..];
    let mut open = Vec::with_capacity(HEAD + data.len().min(FULL));
    for index in 0..count {
        let from = index * FULL;
        let data = &data[from..data.len().min(from + FULL)];
        let first = if index == 0 { FIRST } else { 0 };
        let last = if index == count - 1 { LAST } else { 0 };
        open.clear();
        open.push(match frame {
            Frame::Text(_) => TEXT,
            Frame::Binary(_) => BINARY,
        });
        open.push(first | last);
        open.extend_from_slice(&whole.to_be_bytes());
        open.extend_from_slice(data);
        let (length, after) = rest.split_at_mut(LENGTH);
        let (part, after) = after.split_at_mut(open.len() + TAG);
        let written = noise.write_message(&open, part);
        let written = written.map_err(|_| Wrong("nonce exhausted"))?;
        let written = u16::try_from(written).map_err(|_| Wrong("invalid chunk length"))?;
        length.copy_from_slice(&written.to_be_bytes());
        rest = after;
    }
    Ok(sealed)
}

/// After an error nothing that comes later can be trusted.
pub fn open(sealed: &[u8], noise: &mut TransportState) -> Result<Frame, Wrong> {
    let mut rest = sealed;
    let mut data = vec![];
    let mut head = None;
    let mut index = 0;
    let mut part = vec![0; LONGEST.min(sealed.len())];
    while !rest.is_empty() {
        let (length, after) = rest.split_first_chunk().ok_or(INCOMPLETE)?;
        let length = usize::from(u16::from_be_bytes(*length));
        if length < TAG + HEAD {
            return Err(Wrong("invalid chunk length"));
        }
        let (now, after) = after.split_at_checked(length).ok_or(INCOMPLETE)?;
        if head.is_some_and(|(_, whole)| index == parts(whole)) {
            return Err(Wrong("unexpected chunk after final"));
        }
        let read = noise.read_message(now, &mut part);
        let read = read.map_err(|_| Wrong("authentication failed"))?;
        let (&[kind, place, a, b, c, d], now) =
            part[..read].split_first_chunk().ok_or(INCOMPLETE)?;
        if place & !(FIRST | LAST) != 0 {
            return Err(Wrong("reserved flag set"));
        }
        if kind != TEXT && kind != BINARY {
            return Err(Wrong("invalid frame kind"));
        }
        let whole = u32::from_be_bytes([a, b, c, d]);
        let whole = usize::try_from(whole).map_err(|_| Wrong("frame too large"))?;
        match head {
            None if place & FIRST == 0 => return Err(Wrong("record does not start with FIRST")),
            None => {
                // Checked before there is any memory for it, so that a short message cannot ask
                // for gigabytes.
                if whole > sealed.len() || sealed_length(whole) != sealed.len() {
                    return Err(Wrong("record length mismatch"));
                }
                data.reserve_exact(whole);
                head = Some((kind, whole));
            }
            Some(_) if place & FIRST != 0 => {
                return Err(Wrong("FIRST repeated inside record"));
            }
            Some((before, _)) if before != kind => {
                return Err(Wrong("frame kind changed inside record"));
            }
            Some((_, before)) if before != whole => {
                return Err(Wrong("frame length changed inside record"));
            }
            Some(_) => {}
        }
        index += 1;
        let is_last = index == parts(whole);
        if (place & LAST != 0) != is_last {
            return Err(Wrong("FINAL flag mismatch"));
        }
        let expected = if is_last { whole - data.len() } else { FULL };
        if now.len() != expected {
            return Err(Wrong("chunk size mismatch"));
        }
        data.extend_from_slice(now);
        rest = after;
    }
    match head {
        None => Err(Wrong("empty record")),
        Some((_, whole)) if data.len() != whole => Err(Wrong("record incomplete")),
        Some((TEXT, _)) => String::from_utf8(data)
            .map(Frame::Text)
            .map_err(|_| Wrong("The encoded data was not valid for encoding utf-8")),
        Some(_) => Ok(Frame::Binary(data)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::DaemonKeys;
    use crate::noise;

    fn sides() -> (TransportState, TransportState) {
        let random = |bytes: &mut [u8]| bytes.fill(7);
        let keys = DaemonKeys::new([3; 32]);
        let mut client = noise::client(keys.public(), random).unwrap();
        let mut daemon = noise::daemon(&keys, random).unwrap();
        let (mut message, mut read) = ([0; 100], [0; 100]);
        let length = client.write_message(&[], &mut message).unwrap();
        daemon.read_message(&message[..length], &mut read).unwrap();
        let length = daemon.write_message(&[], &mut message).unwrap();
        client.read_message(&message[..length], &mut read).unwrap();
        (
            client.into_transport_mode().unwrap(),
            daemon.into_transport_mode().unwrap(),
        )
    }

    /// Encrypts parts that a client with the right key, but with a fault, could send.
    fn opened(parts: &[(u8, u8, u32, usize)]) -> Result<Frame, Wrong> {
        let (mut client, mut daemon) = sides();
        let mut sealed = vec![];
        for (kind, place, whole, length) in parts {
            let mut part = vec![*kind, *place];
            part.extend(whole.to_be_bytes());
            part.resize(HEAD + length, b'a');
            let mut encrypted = vec![0; part.len() + TAG];
            client.write_message(&part, &mut encrypted).unwrap();
            sealed.extend(u16::try_from(encrypted.len()).unwrap().to_be_bytes());
            sealed.extend(encrypted);
        }
        open(&sealed, &mut daemon)
    }

    #[test]
    fn a_faulty_client_cannot_make_up_records() {
        const LONG: u32 = FULL as u32 + 1;
        let both = FIRST | LAST;
        assert_eq!(opened(&[(TEXT, both, 2, 2)]), Ok(Frame::Text("aa".into())));
        let whole = opened(&[(BINARY, FIRST, LONG, FULL), (BINARY, LAST, LONG, 1)]);
        assert_eq!(whole, Ok(Frame::Binary(vec![b'a'; FULL + 1])));

        let wrong: [(&[_], _); 12] = [
            (&[(TEXT, both | 4, 2, 2)], "reserved flag set"),
            (&[(2, both, 2, 2)], "invalid frame kind"),
            (&[(TEXT, LAST, 2, 2)], "record does not start with FIRST"),
            (&[(TEXT, FIRST, 2, 2)], "FINAL flag mismatch"),
            (&[(TEXT, both, 3, 2)], "record length mismatch"),
            (&[(TEXT, both, u32::MAX, 2)], "record length mismatch"),
            (
                &[(TEXT, both, 2, 2), (TEXT, both, 2, 2)],
                "record length mismatch",
            ),
            (
                &[(TEXT, FIRST, LONG, FULL), (TEXT, both, LONG, 1)],
                "FIRST repeated inside record",
            ),
            (
                &[(TEXT, FIRST, LONG, FULL), (BINARY, LAST, LONG, 1)],
                "frame kind changed inside record",
            ),
            (
                &[(TEXT, FIRST, LONG, FULL), (TEXT, LAST, LONG + 1, 1)],
                "frame length changed inside record",
            ),
            (
                &[(TEXT, FIRST, LONG, 1), (TEXT, LAST, LONG, FULL)],
                "chunk size mismatch",
            ),
            (
                &[(TEXT, both, LONG, FULL), (TEXT, LAST, LONG, 1)],
                "FINAL flag mismatch",
            ),
        ];
        for (parts, reason) in wrong {
            assert_eq!(opened(parts), Err(Wrong(reason)), "{parts:?}");
        }
    }

    #[test]
    fn the_longest_message_just_fits() {
        // Paseo's own function gives these numbers.
        for (wire, longest) in [(0, 0), (3, 0), (100_000, 74_952), (32 << 20, 25_156_584)] {
            assert_eq!(longest_sealed_in(wire), longest);
        }
        let base64 = |length: usize| sealed_length(length).div_ceil(3) * 4;
        assert!(base64(74_952) <= 100_000 && base64(74_953) > 100_000);
    }

    #[test]
    fn text_has_to_be_text() {
        let (mut client, mut daemon) = sides();
        let mut sealed = [0; LENGTH + HEAD + 1 + TAG];
        sealed[1] = 23;
        let part = [TEXT, FIRST | LAST, 0, 0, 0, 1, 0xff];
        client.write_message(&part, &mut sealed[LENGTH..]).unwrap();
        assert!(open(&sealed, &mut daemon).is_err());
    }
}
