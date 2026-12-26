//! What the daemon and its clients share about Paseo's relay: how a client finds a daemon, and the
//! encryption between the two. Nothing here opens a connection, so it also runs in a browser.
//!
//! The relay passes messages on and must not be able to read, change, repeat or reorder them. The
//! encryption that Paseo had before 0.13.0 let it repeat them, so it is left out here, and whoever
//! offers nothing else is refused. In Paseo a setting can still allow it.

use std::fmt;

mod address;
mod channel;
mod handshake;
mod keys;
mod noise;
mod offer;
mod records;

pub use address::{Address, AddressError};
pub use channel::{Channel, Received};
pub use handshake::{Answer, ClientHandshake, Refused, accept};
pub use keys::{DaemonKeys, PublicKey, WrongKey};
pub use offer::{Offer, OfferError, Relay, RouteId};
pub use records::longest_sealed_in;

/// Paseo's own relay.
pub const HOSTED: &str = "relay.paseo.sh:443";

/// The largest message that a relay passes on.
pub const LARGEST: usize = 32 * 1024 * 1024;

/// Fills a buffer with random bytes that nobody can guess. A browser has another source than the
/// daemon, so each caller brings its own.
///
/// If the source fails, this has to panic. It must never return before the whole buffer is filled,
/// because the encryption would then use keys that others can guess. Paseo throws there.
pub type Random = fn(&mut [u8]);

/// One message of a WebSocket.
#[derive(Clone, PartialEq, Eq)]
pub enum Frame {
    Text(String),
    Binary(Vec<u8>),
}

/// Without the content, which is nobody else's business.
impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Text(_) => "Text",
            Self::Binary(_) => "Binary",
        };
        write!(f, "{kind}({} bytes)", self.bytes().len())
    }
}

impl Frame {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Binary(bytes) => bytes,
        }
    }
}

/// With what a connection has to be closed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct Close {
    pub code: u16,
    pub reason: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_shows_neither_messages_nor_keys() {
        let received = Received::Message(Frame::Text("secret".into()));
        assert_eq!(format!("{received:?}"), "Message(Text(6 bytes))");
        assert_eq!(format!("{:?}", Frame::Binary(vec![1])), "Binary(1 bytes)");
        let keys = DaemonKeys::new([3; 32]);
        assert_eq!(format!("{keys:?}"), "DaemonKeys { .. }");
        assert_eq!(format!("{:?}", keys.public()), "PublicKey { .. }");
    }
}
