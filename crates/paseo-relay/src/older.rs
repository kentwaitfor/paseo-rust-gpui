//! Paseo's first encryption: NaCl's box with one key for the whole connection. Nothing in it says
//! which message comes when, so the relay could repeat one.

use crypto_box::aead::Aead;
use crypto_box::{SalsaBox, SecretKey};

use crate::keys::{PublicKey, WrongKey};
use crate::{Frame, Random};

const NONCE: usize = 24;
const TAG: usize = 16;
pub const WRONG: &str = "Decryption failed";
const SHORT: &str = "Ciphertext bundle too short";

pub struct Older {
    cipher: SalsaBox,
    other: PublicKey,
    random: Random,
}

impl Older {
    pub fn new(secret: &[u8; 32], other: PublicKey, random: Random) -> Result<Self, WrongKey> {
        if other.is_harmful() {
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

    /// The error is in Paseo's words.
    pub fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, &'static str> {
        let (nonce, sealed) = sealed.split_first_chunk::<NONCE>().ok_or(SHORT)?;
        let opened = self.cipher.decrypt(&(*nonce).into(), sealed);
        opened.map_err(|_| WRONG)
    }
}

pub fn sealed_length(length: usize) -> usize {
    length + NONCE + TAG
}
