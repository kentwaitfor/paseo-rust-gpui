//! Requests to the daemon, and what comes back.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::{
    AgentPermissionResolvedMessage, AgentPermissionResponseMessage, ClientFrame,
    SessionInboundMessage, SessionOutboundMessage, UsageListReportsRequestMessage,
    UsageListReportsResponseMessage, WSSessionInbound, WSSessionInboundType,
};
use serde::Deserialize;
use serde_json::Value;

use crate::frames::TooLarge;
use crate::hello::Rejection;

/// A request, together with the one kind of message that answers it.
pub trait Ask: Send + Sync + 'static {
    type Answer;
    /// The names of both in the protocol.
    const NAME: &'static str;
    const ANSWER: &'static str;
    /// How long the client waits for the answer. `None` for as long as the connection lasts.
    const PATIENCE: Option<Duration> = Some(Duration::from_secs(60));

    /// The ID, if what it asks for has one already. `None` for a new one.
    fn own_id(&self) -> Option<RequestId> {
        None
    }
    /// The request under this ID. A subscription asks again after each lost connection.
    fn message(&self, id: &RequestId) -> SessionInboundMessage;
    /// `None` if it is a message of another kind.
    fn answer(message: &SessionOutboundMessage) -> Option<&Self::Answer>;
}

/// Pairs requests with their answers. Each entry names a variant of the request and of the answer,
/// so a pair that does not exist does not compile.
macro_rules! pairs {
    (@it_takes) => { None };
    ($(
        $request:ident($asked:ty) = $name:literal
            => $response:ident($answer:ty) = $answer_name:literal $(within $seconds:literal)? $(as_long_as $it_takes:ident)?,
    )+) => {
        $(
            impl Ask for $asked {
                type Answer = $answer;
                const NAME: &'static str = $name;
                const ANSWER: &'static str = $answer_name;
                $(const PATIENCE: Option<Duration> = Some(Duration::from_secs($seconds));)?
                $(const PATIENCE: Option<Duration> = pairs!(@$it_takes);)?

                #[allow(clippy::useless_conversion, reason = "some take an option")]
                fn message(&self, id: &RequestId) -> SessionInboundMessage {
                    let mut message = self.clone();
                    // Some requests can go without one.
                    message.request_id = id.0.clone().into();
                    SessionInboundMessage::$request(Box::new(message))
                }

                fn answer(message: &SessionOutboundMessage) -> Option<&$answer> {
                    match message {
                        SessionOutboundMessage::$response(answer) => Some(answer),
                        _ => None,
                    }
                }
            }
        )+

        #[cfg(test)]
        pub(super) const PAIRS: &[[(&str, &str); 2]] = &[
            $([(stringify!($request), $name), (stringify!($response), $answer_name)],)+
        ];
    };
}

mod pairs;

/// It goes under the ID of what the agent asked, and there is no response to it as to the others.
/// The daemon tells everybody that the matter is settled.
impl Ask for AgentPermissionResponseMessage {
    type Answer = AgentPermissionResolvedMessage;
    const NAME: &'static str = "agent_permission_response";
    const ANSWER: &'static str = "agent_permission_resolved";
    const PATIENCE: Option<Duration> = Some(Duration::from_secs(15));

    fn own_id(&self) -> Option<RequestId> {
        Some(RequestId(self.request_id.clone()))
    }

    fn message(&self, _: &RequestId) -> SessionInboundMessage {
        SessionInboundMessage::AgentPermissionResponse(Box::new(self.clone()))
    }

    fn answer(message: &SessionOutboundMessage) -> Option<&Self::Answer> {
        match message {
            SessionOutboundMessage::AgentPermissionResolved(answer) => Some(answer),
            _ => None,
        }
    }
}

/// Its reports come before the answer, and name the request. So whoever wants them chooses the ID.
impl Ask for UsageListReportsRequestMessage {
    type Answer = UsageListReportsResponseMessage;
    const NAME: &'static str = "usage.list_reports.request";
    const ANSWER: &'static str = "usage.list_reports.response";

    fn own_id(&self) -> Option<RequestId> {
        Some(RequestId(self.request_id.clone()))
    }

    fn message(&self, _: &RequestId) -> SessionInboundMessage {
        SessionInboundMessage::UsageListReportsRequest(Box::new(self.clone()))
    }

    fn answer(message: &SessionOutboundMessage) -> Option<&Self::Answer> {
        match message {
            SessionOutboundMessage::UsageListReportsResponse(answer) => Some(answer),
            _ => None,
        }
    }
}

/// What ties an answer to its request.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RequestId(pub(crate) String);

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Any request, once its kind no longer matters.
#[derive(Clone)]
pub struct Question {
    pub(crate) name: &'static str,
    pub(crate) answer: &'static str,
    /// `None` to wait as long as the connection lasts.
    pub patience: Option<Duration>,
    /// `None` for a new one.
    pub(crate) id: Option<RequestId>,
    make: Arc<dyn Fn(&RequestId) -> SessionInboundMessage + Send + Sync>,
}

impl<A: Ask> From<A> for Question {
    fn from(asked: A) -> Self {
        Self {
            name: A::NAME,
            answer: A::ANSWER,
            patience: A::PATIENCE,
            id: asked.own_id(),
            make: Arc::new(move |id| asked.message(id)),
        }
    }
}

impl Question {
    pub(crate) fn message(&self, id: &RequestId) -> SessionInboundMessage {
        (self.make)(id)
    }
}

impl fmt::Debug for Question {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Question").field(&self.name).finish()
    }
}

pub(crate) fn in_session(message: SessionInboundMessage) -> ClientFrame {
    ClientFrame::Session(Box::new(WSSessionInbound {
        r#type: WSSessionInboundType::Session,
        message,
    }))
}

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// The connection was not there, or went away. If `sent`, nobody knows whether the daemon did
    /// what it was asked, so it must not simply be asked again.
    #[error("{reason}")]
    Lost { reason: String, sent: bool },
    #[error("{0}")]
    TimedOut(String),
    /// The daemon said no.
    #[error("{}", describe_refusal(error, request.as_deref(), code.as_deref(), *in_answer))]
    Refused {
        /// Fit to show the user.
        error: String,
        code: Option<String>,
        /// The request it speaks of, by its name in the protocol.
        request: Option<String>,
        /// The answer itself said so, and not an error in its place.
        in_answer: bool,
    },
    /// The daemon's answer breaks the protocol.
    #[error("Response validation failed for {0}")]
    Broken(String),
    /// The daemon said that it sent all of a file, but some is missing.
    #[error("File transfer incomplete: expected {expected} bytes, received {received}.")]
    Incomplete { expected: u64, received: u64 },
    #[error("Timeline page for {0} hasNewer without an end cursor")]
    NoEnd(String),
    /// Each page of this chat was from before a rewind.
    #[error("Timeline page for {0} stayed behind a rewind")]
    Rewound(String),
    /// The client did not even ask. It says why.
    #[error("{0}")]
    NotAsked(String),
    #[error("Message is too large to send ({:.1} MiB). The limit is {:.1} MiB, so send fewer or smaller attachments.", mib(*.0), mib(crate::frames::LARGEST))]
    TooLarge(usize),
    #[error(transparent)]
    Rejected(#[from] Rejection),
    #[error("Daemon client closed")]
    Closed,
}

/// As in Paseo, an error in place of the answer names the request, also where the user reads it.
fn describe_refusal(
    error: &str,
    request: Option<&str>,
    code: Option<&str>,
    in_answer: bool,
) -> String {
    if in_answer {
        return error.into();
    }
    let request = request.map(|request| format!(" requestType={request}"));
    let code = code.map(|code| format!(" code={code}"));
    format!(
        "{error}{}{}",
        request.unwrap_or_default(),
        code.unwrap_or_default()
    )
}

impl From<TooLarge> for Failure {
    fn from(TooLarge(size): TooLarge) -> Self {
        Self::TooLarge(size)
    }
}

#[expect(clippy::cast_precision_loss, reason = "one digit is shown")]
fn mib(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// The parts of a message that say where it belongs, whatever its kind.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Label {
    pub kind: String,
    pub request: Option<String>,
    pub subscription: Option<String>,
    /// Some answers carry a refusal in place of what was asked for.
    pub error: Option<String>,
}

#[derive(Deserialize)]
struct Envelope {
    message: Labelled,
}

#[derive(Deserialize)]
struct Labelled {
    r#type: String,
    #[serde(rename = "subscriptionId")]
    subscription: Option<Value>,
    payload: Option<Payload>,
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "requestId")]
    request: Option<Value>,
    #[serde(rename = "subscriptionId")]
    subscription: Option<Value>,
    error: Option<Value>,
}

impl Label {
    /// Reads the label of a session message, also of one that is otherwise broken.
    pub fn read(json: &str) -> Option<Self> {
        let Envelope { message } = serde_json::from_str(json).ok()?;
        let text = |value: Option<Value>| match value {
            Some(Value::String(text)) => Some(text),
            _ => None,
        };
        let (request, subscription, error) = match message.payload {
            Some(payload) => (payload.request, payload.subscription, payload.error),
            None => (None, message.subscription, None),
        };
        Some(Self {
            kind: message.r#type,
            request: text(request),
            subscription: text(subscription),
            error: text(error),
        })
    }

    /// Whether it answers a request, going by its name.
    pub fn is_answer(&self) -> bool {
        self.kind == "rpc_error"
            || ["_response", ".response", "/response"]
                .iter()
                .any(|end| self.kind.ends_with(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_is_read_from_any_message() {
        let read =
            |message: &str| Label::read(&format!(r#"{{"type":"session","message":{message}}}"#));
        let label = read(
            r#"{"type":"a.response","payload":{"requestId":"r","subscriptionId":"s","error":"no","more":[{}]}}"#,
        );
        let label = label.unwrap();
        assert!(label.is_answer());
        assert_eq!(label.request.as_deref(), Some("r"));
        assert_eq!(label.subscription.as_deref(), Some("s"));
        assert_eq!(label.error.as_deref(), Some("no"));

        let label = read(r#"{"type":"update","payload":{"requestId":null,"error":{}}}"#).unwrap();
        assert_eq!((label.request, label.error), (None, None));
        let bare = read(r#"{"type":"update","subscriptionId":"s"}"#).unwrap();
        assert!(!bare.is_answer());
        assert_eq!(bare.subscription.as_deref(), Some("s"));
        assert_eq!(read("7"), None);
    }

    #[test]
    fn every_pair_uses_the_names_of_its_messages() {
        let types = include_str!("../../../crates/paseo-protocol/src/generated/types.rs");
        for (request, name) in pairs::PAIRS.iter().flatten() {
            // The generated enums list each variant with its name.
            let line = format!("        {request}(Box<");
            let named = format!("= \"{name}\",");
            let found = types
                .lines()
                .any(|found| found.starts_with(&line) && found.ends_with(&named));
            assert!(found, "{request} is not {name}");
        }
    }
}
