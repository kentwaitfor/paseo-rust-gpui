//! How a connection starts. The client sends its hello, again every second until the daemon answers.
//! Both hello and answer are JSON in the open, with a Noise message in the field `protected`. Older
//! clients and daemons leave that field out.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::Serialize;
use serde_json::Value;
use snow::HandshakeState;

use crate::channel::{Channel, Side};
use crate::keys::{DaemonKeys, PublicKey, WrongKey};
use crate::noise;
use crate::offer::forgiving;
use crate::older::Older;
use crate::{Close, Frame, Random, Security};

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
    #[error("Invalid peer public key")]
    Key,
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

impl From<WrongKey> for Refused {
    fn from(_: WrongKey) -> Self {
        Self::Key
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
    #[serde(skip_serializing_if = "Option::is_none")]
    protected: Option<Envelope>,
}

impl Written<'_> {
    fn text(&self) -> String {
        // Texts and switches always fit into JSON.
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// The older encryption's answer to a hello, also to a repeated one.
pub fn older_ready(takes_bytes: bool) -> String {
    let ready = Written {
        r#type: READY,
        key: None,
        capabilities: takes_bytes.then_some(Capabilities {
            binary_ciphertext: true,
        }),
        protected: None,
    };
    ready.text()
}

/// What the first version of a greeting has, and every later one too.
pub struct OlderGreeting {
    /// Only in a hello. Only the older encryption uses it.
    pub key: String,
    takes_bytes: bool,
}

struct Greeting {
    older: OlderGreeting,
    protected: Option<Protected>,
}

struct Protected {
    is_known: bool,
    message: String,
}

impl OlderGreeting {
    /// `None` if it is not a whole greeting of this kind.
    pub fn read(found: &Value, kind: &str) -> Option<Self> {
        if found.get("type")? != kind {
            return None;
        }
        let key = match found.get("key").and_then(Value::as_str) {
            Some(key) if !key.trim().is_empty() => key.to_owned(),
            _ if kind == HELLO => return None,
            _ => String::new(),
        };
        let takes_bytes = match found.get("capabilities") {
            None => false,
            Some(all) => match all.as_object()?.get("binaryCiphertext") {
                None => false,
                Some(takes) => takes.as_bool()?,
            },
        };
        Some(Self { key, takes_bytes })
    }
}

impl Greeting {
    fn read(found: &Value, kind: &str) -> Option<Self> {
        let older = OlderGreeting::read(found, kind)?;
        // A wrong field must not look like one that is not there, because that means the older
        // encryption.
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
        Some(Self { older, protected })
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
    least: Security,
    hello: &Frame,
    random: Random,
) -> Result<(Channel, String), Refused> {
    let Frame::Text(hello) = hello else {
        return Err(Refused::Hello);
    };
    let found = serde_json::from_str(hello).map_err(|_| Refused::Hello)?;
    let greeting = Greeting::read(&found, HELLO).ok_or(Refused::Hello)?;
    let Some(protected) = greeting.protected else {
        if least > Security::Older {
            return Err(Refused::OlderClient);
        }
        let older = Older::new(&keys.secret, PublicKey::read(&greeting.older.key)?, random)?;
        let ready = older_ready(greeting.older.takes_bytes);
        let channel = Channel::older(older, greeting.older.takes_bytes, Side::Daemon);
        return Ok((channel, ready));
    };
    let message = protected.message()?;
    let mut noise = noise::daemon(keys, random)?;
    let takes_bytes = takes_bytes(&mut noise, &message)?;
    let answer = written(&mut noise, [1, u8::from(takes_bytes) * BYTES])?;
    let ready = Written {
        r#type: READY,
        key: None,
        capabilities: None,
        protected: Some(Envelope::new(&answer)),
    };
    let ready = ready.text();
    let noise = noise.into_transport_mode()?;
    let channel = Channel::protected(noise, takes_bytes, Some((hello.clone(), ready.clone())));
    Ok((channel, ready))
}

/// A client that waits for the daemon's answer.
pub struct ClientHandshake {
    noise: Box<HandshakeState>,
    older: Older,
    least: Security,
    hello: String,
}

/// What came of a message during the handshake.
pub enum Answer {
    /// It was something else.
    Waiting(ClientHandshake),
    Open(Channel),
}

impl ClientHandshake {
    /// `least` is [`Security::Protected`] if the pairing link says so.
    pub fn new(daemon: &PublicKey, least: Security, random: Random) -> Result<Self, Refused> {
        let mut secret = [0; 32];
        random(&mut secret);
        let own = DaemonKeys::new(secret);
        let older = Older::new(&secret, *daemon, random)?;
        let mut noise = noise::client(daemon, random)?;
        let hello = Written {
            r#type: HELLO,
            key: Some(own.public().write()),
            capabilities: Some(Capabilities {
                binary_ciphertext: true,
            }),
            protected: Some(Envelope::new(&written(&mut noise, ABILITIES)?)),
        };
        Ok(Self {
            noise: Box::new(noise),
            older,
            least,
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
        let Some(protected) = ready.protected else {
            if self.least > Security::Older {
                return Err(Refused::OlderDaemon);
            }
            let channel = Channel::older(self.older, ready.older.takes_bytes, Side::Client);
            return Ok(Answer::Open(channel));
        };
        let takes_bytes = takes_bytes(&mut self.noise, &protected.message()?)?;
        let noise = self.noise.into_transport_mode()?;
        Ok(Answer::Open(Channel::protected(noise, takes_bytes, None)))
    }
}
