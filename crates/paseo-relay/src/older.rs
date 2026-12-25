//! Paseo's first encryption: NaCl's box with one key for the whole connection. Nothing in it says
//! which message comes when, so the relay could repeat one.

use crypto_box::aead::Aead;
use crypto_box::{SalsaBox, SecretKey};

use crate::keys::{PublicKey, WrongKey, is_harmless};
use crate::{Frame, Random};

const NONCE: usize = 24;
const TAG: usize = 16;

pub struct Older {
    cipher: SalsaBox,
    other: PublicKey,
    random: Random,
}

impl Older {
    pub fn new(secret: &[u8; 32], other: PublicKey, random: Random) -> Result<Self, WrongKey> {
        if !is_harmless(secret, &other) {
            return Err(WrongKey);
        }
        let cipher = SalsaBox::new(&other.0.into(), &SecretKey::from(*secret));
        Ok(Self {
            cipher,
            other,
            random,
        })
    }

    /// Whether this is the key of the one on the other side.
    pub fn is_with(&self, other: PublicKey) -> bool {
        self.other == other
    }

    pub fn seal(&self, frame: &Frame) -> Option<Vec<u8>> {
        let mut nonce = [0; NONCE];
        (self.random)(&mut nonce);
        let sealed = self.cipher.encrypt(&nonce.into(), frame.bytes()).ok()?;
        Some([&nonce[..], &sealed].concat())
    }

    pub fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        let (nonce, sealed) = sealed.split_first_chunk::<NONCE>()?;
        self.cipher.decrypt(&(*nonce).into(), sealed).ok()
    }
}

pub fn sealed_length(length: usize) -> usize {
    length + NONCE + TAG
}
