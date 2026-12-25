use std::fmt;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;

use crate::noise;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the key is not 32 bytes in base64")]
pub struct WrongKey;

/// The half of a daemon's keys that is in its pairing links.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PublicKey(pub(crate) [u8; 32]);

/// Without the key, because whoever knows it can pair, as with a link.
impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublicKey").finish_non_exhaustive()
    }
}

impl PublicKey {
    pub fn read(text: &str) -> Result<Self, WrongKey> {
        bytes(text).map(Self)
    }

    pub fn write(&self) -> String {
        BASE64_STANDARD.encode(self.0)
    }
}

/// The lasting keys of a daemon.
#[derive(Clone)]
pub struct DaemonKeys {
    pub(crate) secret: [u8; 32],
    public: PublicKey,
}

/// Without the secret.
impl fmt::Debug for DaemonKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DaemonKeys").finish_non_exhaustive()
    }
}

impl DaemonKeys {
    /// `secret` is in base64.
    pub fn read(secret: &str) -> Result<Self, WrongKey> {
        bytes(secret).map(Self::new)
    }

    pub(crate) fn new(secret: [u8; 32]) -> Self {
        let public = noise::public_key(&secret);
        Self { secret, public }
    }

    pub fn public(&self) -> &PublicKey {
        &self.public
    }
}

fn bytes(text: &str) -> Result<[u8; 32], WrongKey> {
    let bytes = BASE64_STANDARD.decode(text).map_err(|_| WrongKey)?;
    bytes.try_into().map_err(|_| WrongKey)
}
