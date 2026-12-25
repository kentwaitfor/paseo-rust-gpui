//! What the daemon and its clients share about Paseo's relay: how a client finds a daemon, and the
//! encryption between the two. Nothing here opens a connection, so it also runs in a browser.
//!
//! The relay passes messages on and must not be able to read, change, repeat or reorder them.

mod address;
mod channel;
mod handshake;
mod keys;
mod noise;
mod offer;
mod older;
mod records;

pub use address::{Address, AddressError};
pub use channel::{Channel, Received};
pub use handshake::{Answer, ClientHandshake, Refused, accept};
pub use keys::{DaemonKeys, PublicKey, WrongKey};
pub use offer::{Offer, OfferError, Relay, RouteId};

/// Paseo's own relay.
pub const HOSTED: &str = "relay.paseo.sh:443";

/// Fills a buffer with random bytes that nobody can guess. A browser has another source than the
/// daemon, so each caller brings its own.
pub type Random = fn(&mut [u8]);

/// One message of a WebSocket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Text(String),
    Binary(Vec<u8>),
}

impl Frame {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Binary(bytes) => bytes,
        }
    }
}

/// How a connection is encrypted. The later one is better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Security {
    /// What Paseo had at first. The relay could repeat messages. Paseo's setting
    /// `daemon.relay.requireProtectedSecurity` has to be off for a daemon to take it.
    Older,
    /// `Noise_NK_25519_ChaChaPoly_SHA256`.
    Protected,
}

/// With what a connection has to be closed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct Close {
    pub code: u16,
    pub reason: &'static str,
}
