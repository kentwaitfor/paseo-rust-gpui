use std::fmt;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use snow::params::DHChoice;
use snow::resolvers::{CryptoResolver, DefaultResolver};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the key is not 32 bytes in base64")]
pub struct WrongKey;

/// The half of a daemon's keys that is in its pairing links.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicKey(pub(crate) [u8; 32]);

impl PublicKey {
    pub fn read(text: &str) -> Result<Self, WrongKey> {
        bytes(text).map(Self)
    }

    pub fn write(&self) -> String {
        BASE64_STANDARD.encode(self.0)
    }

    /// Some keys give the same result with every other key, so anybody would know it.
    pub(crate) fn is_harmful(&self) -> bool {
        let Some(mut any) = DefaultResolver.resolve_dh(&DHChoice::Curve25519) else {
            return true;
        };
        any.set(&[1; 32]);
        let mut shared = [0; 32];
        any.dh(&self.0, &mut shared).is_err() || shared == [0; 32]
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
        let public = PublicKey(crypto_box::SecretKey::from(secret).public_key().to_bytes());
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
