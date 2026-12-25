use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::Value;
use snow::TransportState;

use crate::handshake::{HELLO, READY};
use crate::offer::forgiving;
use crate::{Close, Frame, records};

/// Browsers do not let a page close a connection with the daemon's code for this.
const FAILED_CLIENT: u16 = 4003;
const FAILED: u16 = 1011;
const OPEN_TEXT: &str = "Received plaintext frame on encrypted channel";

/// An encrypted connection, once both sides have the same keys. After an error it is closed for
/// good, and lets nothing more through.
pub struct Channel {
    /// `None` once it is closed.
    keys: Option<Keys>,
}

struct Keys {
    noise: Box<TransportState>,
    /// Encrypted messages are bytes, and otherwise base64.
    bytes: bool,
    /// Only a daemon has them: the client's hello and the answer.
    greetings: Option<(String, String)>,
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
    pub(crate) fn new(
        noise: TransportState,
        bytes: bool,
        greetings: Option<(String, String)>,
    ) -> Self {
        let noise = Box::new(noise);
        Self {
            keys: Some(Keys {
                noise,
                bytes,
                greetings,
            }),
        }
    }

    /// Encrypts a message. The messages have to be sent in the order of the calls.
    pub fn seal(&mut self, frame: &Frame) -> Result<Frame, Close> {
        let keys = self.keys.as_mut().ok_or_else(closed)?;
        match records::seal(frame, &mut keys.noise) {
            Ok(sealed) if keys.bytes => Ok(Frame::Binary(sealed)),
            Ok(sealed) => Ok(Frame::Text(BASE64_STANDARD.encode(sealed))),
            Err(wrong) => {
                let close = keys.failed(wrong.0);
                self.keys = None;
                Err(close)
            }
        }
    }

    /// Takes a message from the other side.
    pub fn open(&mut self, frame: &Frame) -> Result<Received, Close> {
        let received = self.keys.as_mut().ok_or_else(closed)?.open(frame);
        if received.is_err() {
            self.keys = None;
        }
        received
    }

    /// How long a message gets by the encryption.
    pub fn sealed_length(&self, frame: &Frame) -> usize {
        let sealed = records::sealed_length(frame.bytes().len());
        match &self.keys {
            Some(keys) if !keys.bytes => sealed.div_ceil(3) * 4,
            _ => sealed,
        }
    }
}

fn closed() -> Close {
    Close {
        code: FAILED,
        reason: "Channel not open",
    }
}

/// The JSON of a message that is not encrypted, and `None` for the others.
fn read_open(text: &str) -> Option<Result<Value, serde_json::Error>> {
    let is_open = text.trim_start().starts_with('{');
    is_open.then(|| serde_json::from_str(text))
}

impl Keys {
    fn failed(&self, reason: &'static str) -> Close {
        let is_client = self.greetings.is_none();
        let code = if is_client { FAILED_CLIENT } else { FAILED };
        Close { code, reason }
    }

    fn open(&mut self, frame: &Frame) -> Result<Received, Close> {
        let decoded;
        let sealed = match frame {
            Frame::Binary(sealed) => sealed,
            Frame::Text(text) => {
                if let Some(found) = read_open(text) {
                    let found = found.map_err(|_| self.failed(OPEN_TEXT))?;
                    return match (found["type"].as_str(), &self.greetings) {
                        (Some(HELLO), Some((hello, ready))) if text == hello => {
                            Ok(Received::Again(ready.clone()))
                        }
                        (Some(HELLO), Some(_)) => Err(Close {
                            code: 1008,
                            reason: "E2EE re-handshake transcript mismatch",
                        }),
                        (Some(HELLO | READY), _) => Ok(Received::Nothing),
                        _ => Err(self.failed(OPEN_TEXT)),
                    };
                }
                decoded = forgiving(text).ok_or_else(|| self.failed("record truncated"))?;
                &decoded
            }
        };
        let opened = records::open(sealed, &mut self.noise);
        opened
            .map(Received::Message)
            .map_err(|wrong| self.failed(wrong.0))
    }
}
