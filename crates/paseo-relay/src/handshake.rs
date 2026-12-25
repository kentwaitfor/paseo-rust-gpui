//! How a connection starts. The client sends its hello, again every second until the daemon answers.
//! Both hello and answer are JSON in the open, with a Noise message in the field `protected`. Before
//! Paseo 0.13.0 that field was not there, and such clients and daemons are refused.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::Serialize;
use serde_json::Value;
use snow::HandshakeState;

use crate::channel::Channel;
use crate::keys::{DaemonKeys, PublicKey};
use crate::noise;
use crate::offer::forgiving;
use crate::{Close, Frame, Random};

pub const HELLO: &str = "e2ee_hello";
pub const READY: &str = "e2ee_ready";
const VERSION: u8 = 1;
/// What a client can do, in its first Noise message: a version, and whether it takes encrypted
/// messages as bytes. Everybody does by now. The daemon's answer has the same form.
const ABILITIES: [u8; 2] = [1, BYTES];
const BYTES: u8 = 1;

/// Why the other side cannot connect. What it sent is not repeated here, because this gets into logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("client offered only legacy endpoint security")]
    OlderClient,
    #[error("daemon offered only legacy endpoint security")]
    OlderDaemon,
    #[error("Invalid hello message")]
    Hello,
    #[error("malformed ready envelope")]
    Ready,
    #[error("unsupported protected envelope version")]
    Version,
    #[error("handshake message truncated")]
    Short,
    #[error("invalid DH public key")]
    NoiseKey,
    #[error("authentication failed")]
    Noise,
    #[error("invalid parameter payload")]
    Abilities,
}

impl From<snow::Error> for Refused {
    fn from(error: snow::Error) -> Self {
        match error {
            snow::Error::Input => Self::Short,
            snow::Error::Dh => Self::NoiseKey,
            _ => Self::Noise,
        }
    }
}

impl Refused {
    /// With what a daemon closes the connection.
    pub fn close_by_daemon(self) -> Close {
        match self {
            Self::OlderClient => Close {
                code: 1008,
                reason: "protected endpoint security required",
            },
            _ => Close {
                code: 1011,
                reason: "E2EE handshake failed",
            },
        }
    }

    /// With what a client closes the connection.
    pub fn close_by_client(self) -> Close {
        let reason = match self {
            Self::OlderDaemon => "daemon offered only legacy endpoint security",
            Self::Ready => "malformed ready envelope",
            Self::Version => "unsupported protected envelope version",
            Self::Short => "handshake message truncated",
            Self::NoiseKey => "invalid DH public key",
            Self::Abilities => "invalid parameter payload",
            _ => "authentication failed",
        };
        Close { code: 4002, reason }
    }
}

#[derive(Serialize)]
struct Envelope {
    v: u8,
    message: String,
}

impl Envelope {
    fn new(message: &[u8]) -> Self {
        Self {
            v: VERSION,
            message: BASE64_STANDARD.encode(message),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Capabilities {
    binary_ciphertext: bool,
}

/// The order of the fields is Paseo's.
#[derive(Serialize)]
struct Written<'a> {
    r#type: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    capabilities: Option<Capabilities>,
    protected: Envelope,
}

impl Written<'_> {
    fn text(&self) -> String {
        // Texts and switches always fit into JSON.
        serde_json::to_string(self).unwrap_or_default()
    }
}

struct Greeting {
    /// Not there in the older encryption.
    protected: Option<Protected>,
}

struct Protected {
    is_known: bool,
    message: String,
}

impl Greeting {
    /// `None` if it is not a whole greeting of this kind.
    fn read(found: &Value, kind: &str) -> Option<Self> {
        if found.get("type")? != kind {
            return None;
        }
        // Nothing uses the key and these capabilities any more, but Paseo still checks them.
        let key = found.get("key").and_then(Value::as_str);
        if kind == HELLO && key?.trim().is_empty() {
            return None;
        }
        if let Some(all) = found.get("capabilities")
            && let Some(takes) = all.as_object()?.get("binaryCiphertext")
        {
            takes.as_bool()?;
        }
        // A wrong field must not look like one that is not there.
        let protected = match found.get("protected") {
            None => None,
            Some(envelope) => {
                let message = envelope.get("message")?.as_str()?;
                Some(Protected {
                    is_known: envelope.get("v")?.as_f64()? == f64::from(VERSION),
                    message: Some(message).filter(|message| !message.is_empty())?.into(),
                })
            }
        };
        Some(Self { protected })
    }
}

impl Protected {
    fn message(&self) -> Result<Vec<u8>, Refused> {
        if !self.is_known {
            return Err(Refused::Version);
        }
        forgiving(&self.message).ok_or(Refused::Noise)
    }
}

/// Reads a Noise message, and whether the sender takes encrypted messages as bytes.
fn takes_bytes(noise: &mut HandshakeState, message: &[u8]) -> Result<bool, Refused> {
    let mut read = vec![0; message.len()];
    let length = noise.read_message(message, &mut read)?;
    match read[..length] {
        [1, abilities] if abilities & !BYTES == 0 => Ok(abilities & BYTES != 0),
        _ => Err(Refused::Abilities),
    }
}

fn written(noise: &mut HandshakeState, abilities: [u8; 2]) -> Result<Vec<u8>, Refused> {
    let mut message = vec![0; 128];
    let length = noise.write_message(&abilities, &mut message)?;
    message.truncate(length);
    Ok(message)
}

/// Lets a client in, or not. `hello` is its first message, and the text is the answer to it.
pub fn accept(
    keys: &DaemonKeys,
    hello: &Frame,
    random: Random,
) -> Result<(Channel, String), Refused> {
    let Frame::Text(hello) = hello else {
        return Err(Refused::Hello);
    };
    let found = serde_json::from_str(hello).map_err(|_| Refused::Hello)?;
    let greeting = Greeting::read(&found, HELLO).ok_or(Refused::Hello)?;
    let protected = greeting.protected.ok_or(Refused::OlderClient)?;
    let message = protected.message()?;
    let mut noise = noise::daemon(keys, random)?;
    let takes_bytes = takes_bytes(&mut noise, &message)?;
    let answer = written(&mut noise, [1, u8::from(takes_bytes) * BYTES])?;
    let ready = Written {
        r#type: READY,
        key: None,
        capabilities: None,
        protected: Envelope::new(&answer),
    };
    let ready = ready.text();
    let noise = noise.into_transport_mode()?;
    let channel = Channel::new(noise, takes_bytes, Some((hello.clone(), ready.clone())));
    Ok((channel, ready))
}

/// A client that waits for the daemon's answer.
pub struct ClientHandshake {
    noise: Box<HandshakeState>,
    hello: String,
}

/// What came of a message during the handshake.
pub enum Answer {
    /// It was something else.
    Waiting(ClientHandshake),
    Open(Channel),
}

impl ClientHandshake {
    pub fn new(daemon: &PublicKey, random: Random) -> Result<Self, Refused> {
        // Only the older encryption needed this key, but daemons still want one in every hello.
        let mut secret = [0; 32];
        random(&mut secret);
        let own = noise::public_key(&secret);
        let mut noise = noise::client(daemon, random)?;
        let hello = Written {
            r#type: HELLO,
            key: Some(own.write()),
            capabilities: Some(Capabilities {
                binary_ciphertext: true,
            }),
            protected: Envelope::new(&written(&mut noise, ABILITIES)?),
        };
        Ok(Self {
            noise: Box::new(noise),
            hello: hello.text(),
        })
    }

    /// To be sent now and then every second, always with the same letters.
    pub fn hello(&self) -> &str {
        &self.hello
    }

    pub fn read(mut self, frame: &Frame) -> Result<Answer, Refused> {
        let Frame::Text(text) = frame else {
            return Ok(Answer::Waiting(self));
        };
        let found: Value = serde_json::from_str(text).unwrap_or_default();
        if found["type"] != READY {
            return Ok(Answer::Waiting(self));
        }
        let ready = Greeting::read(&found, READY).ok_or(Refused::Ready)?;
        let protected = ready.protected.ok_or(Refused::OlderDaemon)?;
        let takes_bytes = takes_bytes(&mut self.noise, &protected.message()?)?;
        let noise = self.noise.into_transport_mode()?;
        Ok(Answer::Open(Channel::new(noise, takes_bytes, None)))
    }
}
