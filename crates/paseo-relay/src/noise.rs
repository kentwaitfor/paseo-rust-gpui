//! The handshake `Noise_NK_25519_ChaChaPoly_SHA256`: the client knows the daemon's key from the
//! pairing link, and the daemon does not know the client.

use snow::params::{CipherChoice, DHChoice, HashChoice, NoiseParams};
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::types::{Cipher, Dh, Hash, Random as Source};
use snow::{Builder, Error, HandshakeState};

use crate::Random;
use crate::keys::{DaemonKeys, PublicKey};

const NAME: &str = "Noise_NK_25519_ChaChaPoly_SHA256";
/// Ties the keys to this use of them.
const PROLOGUE: &[u8] = b"paseo-relay-e2ee/1";
/// What the authentication adds to a message.
pub const TAG: usize = 16;
/// The longest message with its tag.
pub const LONGEST: usize = 65535;

pub fn client(daemon: &PublicKey, random: Random) -> Result<HandshakeState, Error> {
    let builder = builder(random)?.prologue(PROLOGUE)?;
    builder.remote_public_key(&daemon.0)?.build_initiator()
}

pub fn daemon(keys: &DaemonKeys, random: Random) -> Result<HandshakeState, Error> {
    let builder = builder(random)?.prologue(PROLOGUE)?;
    builder.local_private_key(&keys.secret)?.build_responder()
}

pub fn public_key(secret: &[u8; 32]) -> PublicKey {
    let own = DefaultResolver.resolve_dh(&DHChoice::Curve25519);
    let mut own = own.expect("snow is built with this curve");
    own.set(secret);
    let mut public = [0; 32];
    public.copy_from_slice(own.pubkey());
    PublicKey(public)
}

fn builder(random: Random) -> Result<Builder<'static>, Error> {
    let name: NoiseParams = NAME.parse()?;
    Ok(Builder::with_resolver(name, Box::new(Parts(random))))
}

/// snow's own parts, with the caller's random numbers.
struct Parts(Random);

impl CryptoResolver for Parts {
    fn resolve_rng(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(Numbers(self.0)))
    }

    fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn Dh>> {
        let own = DefaultResolver.resolve_dh(choice)?;
        Some(Box::new(Careful(own)))
    }

    fn resolve_hash(&self, choice: &HashChoice) -> Option<Box<dyn Hash>> {
        DefaultResolver.resolve_hash(choice)
    }

    fn resolve_cipher(&self, choice: &CipherChoice) -> Option<Box<dyn Cipher>> {
        DefaultResolver.resolve_cipher(choice)
    }
}

struct Numbers(Random);

impl Source for Numbers {
    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
        (self.0)(bytes);
        Ok(())
    }
}

/// Like Paseo, and unlike snow, this refuses keys with which everybody would know the result.
struct Careful(Box<dyn Dh>);

impl Dh for Careful {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn pub_len(&self) -> usize {
        self.0.pub_len()
    }

    fn priv_len(&self) -> usize {
        self.0.priv_len()
    }

    fn set(&mut self, secret: &[u8]) {
        self.0.set(secret);
    }

    fn generate(&mut self, random: &mut dyn Source) -> Result<(), Error> {
        self.0.generate(random)
    }

    fn pubkey(&self) -> &[u8] {
        self.0.pubkey()
    }

    fn privkey(&self) -> &[u8] {
        self.0.privkey()
    }

    fn dh(&self, public: &[u8], shared: &mut [u8]) -> Result<(), Error> {
        self.0.dh(public, shared)?;
        let is_known = shared[..self.dh_len()].iter().all(|byte| *byte == 0);
        if is_known { Err(Error::Dh) } else { Ok(()) }
    }

    fn dh_len(&self) -> usize {
        self.0.dh_len()
    }
}
