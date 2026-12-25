use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::Value;
use snow::TransportState;

use crate::handshake::{HELLO, OlderGreeting, READY, older_ready};
use crate::keys::PublicKey;
use crate::offer::forgiving;
use crate::older::Older;
use crate::{Close, Frame, Security, older, records};

/// Browsers do not let a page close a connection with the daemon's code for this.
const FAILED_CLIENT: u16 = 4003;
const FAILED: u16 = 1011;
const OPEN_TEXT: &str = "Received plaintext frame on encrypted channel";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Client,
    Daemon,
}

/// An encrypted connection, once both sides have the same keys. After an error it is closed for
/// good, and the keys are gone.
pub struct Channel {
    state: State,
}

enum State {
    Protected {
        noise: Box<TransportState>,
        /// Encrypted messages are bytes, and otherwise base64.
        bytes: bool,
        /// Only a daemon has them: the client's hello and the answer.
        greetings: Option<(String, String)>,
    },
    Older {
        older: Older,
        bytes: bool,
        side: Side,
    },
    Closed,
}

/// What a message from the other side means.
#[derive(Debug, PartialEq, Eq)]
pub enum Received {
    Message(Frame),
    /// The client did not hear the daemon's answer yet. This is to be sent again.
    Again(String),
    /// A repeated greeting that needs no answer.
    Nothing,
}

impl Channel {
    pub(crate) fn protected(
        noise: TransportState,
        bytes: bool,
        greetings: Option<(String, String)>,
    ) -> Self {
        let noise = Box::new(noise);
        Self {
            state: State::Protected {
                noise,
                bytes,
                greetings,
            },
        }
    }

    pub(crate) fn older(older: Older, bytes: bool, side: Side) -> Self {
        Self {
            state: State::Older { older, bytes, side },
        }
    }

    /// `None` once it is closed.
    pub fn security(&self) -> Option<Security> {
        match self.state {
            State::Protected { .. } => Some(Security::Protected),
            State::Older { .. } => Some(Security::Older),
            State::Closed => None,
        }
    }

    /// Encrypts a message. The messages have to be sent in the order of the calls.
    pub fn seal(&mut self, frame: &Frame) -> Result<Frame, Close> {
        let sealed = match &mut self.state {
            State::Protected {
                noise,
                bytes,
                greetings,
            } => match records::seal(frame, noise) {
                Ok(sealed) if *bytes => Ok(Frame::Binary(sealed)),
                Ok(sealed) => Ok(Frame::Text(BASE64_STANDARD.encode(sealed))),
                Err(wrong) => Err(failed(greetings.is_none(), wrong.0)),
            },
            State::Older { older, bytes, .. } => match older.seal(frame) {
                // The kind of the message is only in the kind of the encrypted one.
                Some(sealed) if *bytes && matches!(frame, Frame::Binary(_)) => {
                    Ok(Frame::Binary(sealed))
                }
                Some(sealed) => Ok(Frame::Text(BASE64_STANDARD.encode(sealed))),
                None => Err(failed(false, "Encryption failed")),
            },
            State::Closed => Err(closed()),
        };
        self.close_after(sealed)
    }

    /// Takes a message from the other side.
    pub fn open(&mut self, frame: &Frame) -> Result<Received, Close> {
        let received = match &mut self.state {
            State::Protected {
                noise, greetings, ..
            } => open_protected(frame, noise, greetings.as_ref()),
            State::Older { older, bytes, side } => open_older(frame, older, *bytes, *side),
            State::Closed => Err(closed()),
        };
        self.close_after(received)
    }

    /// How long a message gets by the encryption.
    pub fn sealed_length(&self, frame: &Frame) -> usize {
        let length = frame.bytes().len();
        let (sealed, bytes) = match &self.state {
            State::Older { bytes, .. } => (
                older::sealed_length(length),
                *bytes && matches!(frame, Frame::Binary(_)),
            ),
            State::Protected { bytes, .. } => (records::sealed_length(length), *bytes),
            State::Closed => (records::sealed_length(length), true),
        };
        if bytes {
            sealed
        } else {
            sealed.div_ceil(3) * 4
        }
    }

    fn close_after<T>(&mut self, result: Result<T, Close>) -> Result<T, Close> {
        if result.is_err() {
            self.state = State::Closed;
        }
        result
    }
}

fn closed() -> Close {
    failed(false, "Channel not open")
}

fn failed(by_client: bool, reason: &'static str) -> Close {
    let code = if by_client { FAILED_CLIENT } else { FAILED };
    Close { code, reason }
}

/// The JSON of a message that is not encrypted, and `None` for the others.
fn read_open(text: &str) -> Option<Result<Value, serde_json::Error>> {
    let is_open = text.trim_start().starts_with('{');
    is_open.then(|| serde_json::from_str(text))
}

fn open_protected(
    frame: &Frame,
    noise: &mut TransportState,
    greetings: Option<&(String, String)>,
) -> Result<Received, Close> {
    let failed = |reason| failed(greetings.is_none(), reason);
    let decoded;
    let sealed = match frame {
        Frame::Binary(sealed) => sealed,
        Frame::Text(text) => {
            if let Some(found) = read_open(text) {
                let found = found.map_err(|_| failed(OPEN_TEXT))?;
                return match (found["type"].as_str(), greetings) {
                    (Some(HELLO), Some((hello, ready))) if text == hello => {
                        Ok(Received::Again(ready.clone()))
                    }
                    (Some(HELLO), Some(_)) => Err(Close {
                        code: 1008,
                        reason: "E2EE re-handshake transcript mismatch",
                    }),
                    (Some(HELLO | READY), _) => Ok(Received::Nothing),
                    _ => Err(failed(OPEN_TEXT)),
                };
            }
            decoded = forgiving(text).ok_or_else(|| failed("record truncated"))?;
            &decoded
        }
    };
    let opened = records::open(sealed, noise);
    opened
        .map(Received::Message)
        .map_err(|wrong| failed(wrong.0))
}

fn open_older(frame: &Frame, older: &Older, bytes: bool, side: Side) -> Result<Received, Close> {
    let failed = |reason| failed(false, reason);
    let decoded;
    let sealed = match frame {
        Frame::Binary(sealed) if bytes => sealed,
        Frame::Binary(_) => return Err(failed(older::WRONG)),
        Frame::Text(text) => {
            if let Some(Ok(found)) = read_open(text) {
                if side == Side::Daemon
                    && let Some(hello) = OlderGreeting::read(&found, HELLO)
                {
                    let key = PublicKey::read(&hello.key).ok();
                    let key = key.filter(|key| !key.is_harmful());
                    let key = key.ok_or_else(|| failed(older::WRONG))?;
                    if older.is_with(key) {
                        return Ok(Received::Again(older_ready(bytes)));
                    }
                    return Err(Close {
                        code: 1008,
                        reason: "E2EE re-handshake key mismatch",
                    });
                }
                let is_known = [HELLO, READY].map(|kind| OlderGreeting::read(&found, kind));
                if is_known.iter().any(Option::is_some) {
                    return Ok(Received::Nothing);
                }
                return Err(failed(OPEN_TEXT));
            }
            // What is not base64 fails like a message with the wrong key.
            decoded = forgiving(text).unwrap_or_else(|| vec![0; text.len() / 4 * 3]);
            &decoded
        }
    };
    let opened = older.open(sealed).map_err(failed)?;
    let opened = match String::from_utf8(opened) {
        Ok(text) if !bytes || matches!(frame, Frame::Text(_)) => Frame::Text(text),
        Ok(text) => Frame::Binary(text.into_bytes()),
        // The oldest ones do not say which kind it was.
        Err(error) if !bytes || matches!(frame, Frame::Binary(_)) => {
            Frame::Binary(error.into_bytes())
        }
        Err(_) => {
            return Err(failed("The encoded data was not valid for encoding utf-8"));
        }
    };
    Ok(Received::Message(opened))
}
