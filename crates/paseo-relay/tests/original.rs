//! Repeats talks between Paseo's own daemon and client, which `original/record.mjs` recorded. With
//! the same keys and random numbers, everything that goes over the relay has to be the same.

use std::cell::Cell;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use paseo_relay::{
    Answer, Channel, ClientHandshake, Close, DaemonKeys, Frame, Received, Security, accept,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Talk {
    name: String,
    client: String,
    daemon: String,
    /// The side that was Paseo's first version. The port has no such client or daemon, and only
    /// leaves out what that version does not have.
    old: Option<String>,
    start: Vec<Event>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    step: Act,
    happened: Vec<Event>,
}

#[derive(Deserialize)]
struct Act {
    at: String,
    send: Option<Content>,
    wire: Option<usize>,
    cut: Option<usize>,
    flip: Option<usize>,
    join: Option<usize>,
    swap: Option<(String, String)>,
    #[serde(flatten)]
    content: Content,
}

#[derive(Deserialize)]
struct Content {
    text: Option<String>,
    bytes: Option<String>,
    many: Option<u32>,
    r#as: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Event {
    wire: Option<usize>,
    #[serde(flatten)]
    data: Data,
    got: Option<Data>,
    close: Option<(u16, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
struct Data {
    text: Option<String>,
    bytes: Option<String>,
    length: Option<usize>,
    sum: Option<String>,
}

impl Content {
    fn frame(&self) -> Frame {
        if let Some(count) = self.many {
            let many: Vec<u8> = (0..count)
                .map(|index| ((index * 13 + 1) & 0x7f) as u8)
                .collect();
            return match self.r#as.as_deref() {
                Some("text") => Frame::Text(String::from_utf8(many).unwrap()),
                _ => Frame::Binary(many),
            };
        }
        match (&self.text, &self.bytes) {
            (Some(text), _) => Frame::Text(text.clone()),
            (None, Some(bytes)) => Frame::Binary(BASE64_STANDARD.decode(bytes).unwrap()),
            (None, None) => panic!("the recording has no message here"),
        }
    }
}

fn bytes(frame: &Frame) -> &[u8] {
    match frame {
        Frame::Text(text) => text.as_bytes(),
        Frame::Binary(bytes) => bytes,
    }
}

impl From<&Frame> for Data {
    fn from(frame: &Frame) -> Self {
        let bytes = bytes(frame);
        if bytes.len() > 2000 {
            let sum = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| {
                (sum ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
            });
            return Self {
                length: Some(bytes.len()),
                sum: Some(format!("{sum:x}")),
                ..Self::default()
            };
        }
        match frame {
            Frame::Text(text) => Self {
                text: Some(text.clone()),
                ..Self::default()
            },
            Frame::Binary(bytes) => Self {
                bytes: Some(BASE64_STANDARD.encode(bytes)),
                ..Self::default()
            },
        }
    }
}

thread_local! {
    static CLIENT: Cell<u32> = const { Cell::new(5) };
    static DAEMON: Cell<u32> = const { Cell::new(1234) };
}

fn next(numbers: &Cell<u32>, bytes: &mut [u8]) {
    for byte in bytes {
        numbers.set((numbers.get() * 73 + 41) % 65521);
        *byte = (numbers.get() & 0xff) as u8;
    }
}

fn clients(bytes: &mut [u8]) {
    CLIENT.with(|numbers| next(numbers, bytes));
}

fn daemons(bytes: &mut [u8]) {
    DAEMON.with(|numbers| next(numbers, bytes));
}

fn least(name: &str) -> Security {
    match name {
        "protected" => Security::Protected,
        _ => Security::Older,
    }
}

enum Client {
    Waiting(ClientHandshake),
    Open(Channel),
    Closed,
}

/// Both ends, and all that went over the relay.
struct Relay {
    keys: DaemonKeys,
    least: Security,
    is_daemon_old: bool,
    client: Client,
    daemon: Option<Channel>,
    wires: Vec<Frame>,
    happened: Vec<Event>,
}

impl Relay {
    fn sends(&mut self, frame: Frame) {
        self.happened.push(Event {
            wire: Some(self.wires.len()),
            data: Data::from(&frame),
            got: None,
            close: None,
        });
        self.wires.push(frame);
    }

    fn closes(&mut self, close: &Close) {
        self.happened.push(Event {
            wire: None,
            data: Data::default(),
            got: None,
            close: Some((close.code, close.reason.to_owned())),
        });
    }

    fn receives(&mut self, received: Result<Received, Close>) {
        match received {
            Ok(Received::Message(frame)) => self.happened.push(Event {
                wire: None,
                data: Data::default(),
                got: Some(Data::from(&frame)),
                close: None,
            }),
            Ok(Received::Again(ready)) => self.sends(Frame::Text(ready)),
            Ok(Received::Nothing) => {}
            Err(close) => self.closes(&close),
        }
    }

    fn channel(&mut self, at: &str) -> &mut Channel {
        match (at, &mut self.client) {
            ("client", Client::Open(channel)) => channel,
            ("daemon", _) => self.daemon.as_mut().expect("the daemon let nobody in"),
            _ => panic!("the client is not connected"),
        }
    }

    fn act(&mut self, act: &Act) {
        if let Some(send) = &act.send {
            let frame = send.frame();
            let channel = self.channel(&act.at);
            let length = channel.sealed_length(&frame);
            let sealed = channel.seal(&frame).unwrap();
            assert_eq!(bytes(&sealed).len(), length);
            return self.sends(sealed);
        }
        let frame = self.changed(act);
        if act.at == "client" {
            let read = match std::mem::replace(&mut self.client, Client::Closed) {
                Client::Waiting(client) => client.read(&frame),
                mut open @ Client::Open(_) => {
                    let Client::Open(channel) = &mut open else {
                        unreachable!()
                    };
                    let received = channel.open(&frame);
                    self.client = open;
                    return self.receives(received);
                }
                Client::Closed => panic!("the client is closed"),
            };
            match read {
                Ok(Answer::Waiting(client)) => self.client = Client::Waiting(client),
                Ok(Answer::Open(channel)) => self.client = Client::Open(channel),
                Err(refused) => self.closes(&refused.close_by_client()),
            }
        } else if let Some(channel) = &mut self.daemon {
            let received = channel.open(&frame);
            self.receives(received);
        } else {
            let mut frame = frame;
            if let Frame::Text(hello) = &mut frame
                && self.is_daemon_old
            {
                *hello = without_protected(hello);
            }
            match accept(&self.keys, self.least, &frame, daemons) {
                Ok((channel, ready)) => {
                    self.daemon = Some(channel);
                    self.sends(Frame::Text(ready));
                }
                Err(refused) => self.closes(&refused.close_by_daemon()),
            }
        }
    }

    /// What arrives, after a relay that is not honest.
    fn changed(&self, act: &Act) -> Frame {
        let Some(wire) = act.wire else {
            return act.content.frame();
        };
        let mut frame = self.wires[wire].clone();
        match &mut frame {
            Frame::Text(text) => {
                if let Some((before, after)) = &act.swap {
                    assert!(text.contains(before));
                    *text = text.replacen(before, after, 1);
                }
            }
            Frame::Binary(sealed) => {
                sealed.truncate(act.cut.unwrap_or(usize::MAX));
                if let Some(place) = act.flip {
                    sealed[place] ^= 1;
                }
                if let Some(join) = act.join {
                    sealed.extend_from_slice(bytes(&self.wires[join]));
                }
            }
        }
        frame
    }
}

fn repeat(talk: &Talk) {
    CLIENT.set(5);
    DAEMON.set(1234);
    let secret: Vec<u8> = (0..32).map(|index| index * 5 + 9).collect();
    let keys = DaemonKeys::read(&BASE64_STANDARD.encode(secret)).unwrap();
    let client = ClientHandshake::new(keys.public(), least(&talk.client), clients).unwrap();
    let mut hello = client.hello().to_owned();
    if talk.old.as_deref() == Some("client") {
        hello = without_protected(&hello);
        // It takes no random numbers for the other encryption.
        CLIENT.set(5);
        clients(&mut [0; 32]);
    } else {
        // Paseo takes 48 numbers for a key and leaves the last 16 out.
        clients(&mut [0; 16]);
    }
    let mut relay = Relay {
        keys,
        least: least(&talk.daemon),
        is_daemon_old: talk.old.as_deref() == Some("daemon"),
        client: Client::Waiting(client),
        daemon: None,
        wires: vec![],
        happened: vec![],
    };
    relay.sends(Frame::Text(hello));
    assert_eq!(relay.happened, talk.start, "{}", talk.name);
    for (index, step) in talk.steps.iter().enumerate() {
        relay.happened.clear();
        relay.act(&step.step);
        assert_eq!(relay.happened, step.happened, "{}, step {index}", talk.name);
    }
}

/// The hello of Paseo's first version.
fn without_protected(hello: &str) -> String {
    let at = hello.find(r#","protected":"#).unwrap();
    format!("{}}}", &hello[..at])
}

#[test]
fn everything_on_the_relay_is_the_same_as_with_paseo() {
    let talks: Vec<Talk> = serde_json::from_str(include_str!("original/talks.json")).unwrap();
    assert!(talks.len() > 70);
    let failed = talks.iter().filter(|talk| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| repeat(talk))).is_err()
    });
    assert_eq!(failed.count(), 0);
}
