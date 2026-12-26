//! The encryption between a client and a daemon with a relay between them.
//!
//! It lies between the socket and the connection: the socket's reports go in, and what the
//! connection would hear without a relay comes out.

use std::time::Duration;

use paseo_client::frames::Frame;
use paseo_relay::{Answer, Channel, ClientHandshake, Close, PublicKey, Received};

use crate::network::Report;

/// How long the daemon has to answer before it is greeted again. It may not have been there yet.
const AGAIN: Duration = Duration::from_secs(1);

pub(crate) struct Tunnel {
    daemon: PublicKey,
    state: State,
}

enum State {
    /// The relay has not answered yet.
    Waiting,
    Greeting {
        handshake: ClientHandshake,
        /// When to say hello again.
        again: Duration,
    },
    Open(Channel),
    Closed,
}

/// What to do for something that happened, first the one and then the other.
#[derive(Default)]
pub(crate) struct Steps {
    pub send: Option<Frame>,
    pub close: Option<Close>,
    pub tell: Option<Report>,
}

impl Steps {
    fn send(frame: Frame) -> Self {
        Self {
            send: Some(frame),
            ..Self::default()
        }
    }

    fn tell(report: Report) -> Self {
        Self {
            tell: Some(report),
            ..Self::default()
        }
    }

    /// The relay puts its own reason in place of ours, so the connection hears it from here.
    fn close(close: Close) -> Self {
        Self {
            tell: Some(Report::Closed {
                code: Some(close.code),
                reason: close.reason.into(),
            }),
            close: Some(close),
            send: None,
        }
    }
}

impl Tunnel {
    pub fn new(daemon: PublicKey) -> Self {
        Self {
            daemon,
            state: State::Waiting,
        }
    }

    pub fn wake_at(&self) -> Option<Duration> {
        match &self.state {
            State::Greeting { again, .. } => Some(*again),
            State::Waiting | State::Open(_) | State::Closed => None,
        }
    }

    /// Says hello again, if it is time for it.
    pub fn tick(&mut self, now: Duration) -> Steps {
        match &mut self.state {
            State::Greeting { handshake, again } if *again <= now => {
                *again = now + AGAIN;
                Steps::send(Frame::Text(handshake.hello().into()))
            }
            _ => Steps::default(),
        }
    }

    pub fn hear(&mut self, now: Duration, report: Report) -> Steps {
        match report {
            Report::Opened => self.greet(now),
            Report::Received(frame) => self.receive(now, frame),
            // The reason of a failure can follow with the end.
            Report::Failed(_) | Report::Closed { .. } => Steps::tell(report),
        }
    }

    /// Encrypts what goes out. Before the daemon has answered, nothing may.
    pub fn seal(&mut self, frame: Frame) -> Steps {
        let State::Open(channel) = &mut self.state else {
            return Steps::default();
        };
        match channel.seal(&outward(frame)) {
            Ok(sealed) => Steps::send(inward(sealed)),
            Err(close) => self.end(close),
        }
    }

    fn greet(&mut self, now: Duration) -> Steps {
        match ClientHandshake::new(&self.daemon, random) {
            Ok(handshake) => {
                let hello = handshake.hello().into();
                let again = now + AGAIN;
                self.state = State::Greeting { handshake, again };
                Steps::send(Frame::Text(hello))
            }
            Err(refused) => self.end(refused.close_by_client()),
        }
    }

    fn receive(&mut self, now: Duration, frame: Frame) -> Steps {
        let frame = outward(frame);
        match std::mem::replace(&mut self.state, State::Closed) {
            State::Greeting { handshake, again } => match handshake.read(&frame) {
                Ok(Answer::Open(channel)) => {
                    self.state = State::Open(channel);
                    Steps::tell(Report::Opened)
                }
                Ok(Answer::Waiting(handshake)) => {
                    self.state = State::Greeting { handshake, again };
                    self.tick(now)
                }
                Err(refused) => self.end(refused.close_by_client()),
            },
            State::Open(mut channel) => match channel.open(&frame) {
                Ok(received) => {
                    self.state = State::Open(channel);
                    match received {
                        Received::Message(frame) => Steps::tell(Report::Received(inward(frame))),
                        Received::Again(_) | Received::Nothing => Steps::default(),
                    }
                }
                Err(close) => self.end(close),
            },
            State::Waiting => {
                self.state = State::Waiting;
                Steps::default()
            }
            State::Closed => Steps::default(),
        }
    }

    fn end(&mut self, close: Close) -> Steps {
        self.state = State::Closed;
        Steps::close(close)
    }
}

/// Without good random numbers others could guess the keys.
fn random(bytes: &mut [u8]) {
    getrandom::fill(bytes).expect("the system has random numbers");
}

fn outward(frame: Frame) -> paseo_relay::Frame {
    match frame {
        Frame::Text(text) => paseo_relay::Frame::Text(text),
        Frame::Binary(bytes) => paseo_relay::Frame::Binary(bytes),
    }
}

fn inward(frame: paseo_relay::Frame) -> Frame {
    match frame {
        paseo_relay::Frame::Text(text) => Frame::Text(text),
        paseo_relay::Frame::Binary(bytes) => Frame::Binary(bytes),
    }
}
