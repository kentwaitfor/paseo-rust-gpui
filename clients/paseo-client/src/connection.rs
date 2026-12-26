//! One client's connection to one daemon, over as many WebSockets as it takes.
//!
//! The owner of a [`Connection`] tells it what happened, does what [`Connection::next_effect`]
//! says until there is nothing left, and calls [`Connection::tick`] at [`Connection::wake_at`].

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::text::from_wire;
use paseo_protocol::{
    ClientFrame, DaemonFrame, DecodeError, FileUploadRequest, FileUploadRequestType,
    SessionInboundMessage, SessionOutboundMessage, SubscriptionReleaseRequest,
    SubscriptionReleaseRequestType, WSPingMessage, WSPingMessageType, decode, encode,
};

use crate::address::Address;
use crate::chat::Time;
use crate::files::{self, Downloads, Read, ReadFile};
use crate::frames::{Agreed, Frame, Limits, TooLarge, Wire};
use crate::hello::{Introduction, Rejection, ServerInfo};
pub use crate::liveness::MeasurementId;
use crate::liveness::{self, Liveness, Next};
use crate::questions::{Failure, Label, Question, RequestId, in_session};
use crate::time::{Moment, Timers};
use crate::upload::{self, File, Uploads};

/// A connection attempt that is older than this is given up when the user comes back.
const STALE_ATTEMPT: Duration = Duration::from_secs(3);
/// Browsers report an error without a reason, and the reason right after.
const REASON_MAY_FOLLOW: Duration = Duration::from_millis(250);
/// How long a request waits for the connection.
const QUEUE_PATIENCE: Duration = Duration::from_secs(60);

/// The daemon and the client could not agree on how to encrypt. Trying again does not help.
const INSECURE: u16 = 4002;

/// How long the daemon has to keep a file, once it has all of it.
const UPLOAD_PATIENCE: Duration = Duration::from_secs(60);

const RELEASE_FAILED: &str = "Subscription release failed";

pub struct Settings {
    pub address: Address,
    pub introduction: Introduction,
    /// The ID that the daemon has to have to let the app in, if that is known. Another daemon does
    /// not count.
    pub server_id: Option<String>,
    pub retry: Retry,
    /// How long the daemon has to take the client in.
    pub connect_patience: Duration,
    /// Whether to check all the time that the daemon is still there.
    pub checks_regularly: bool,
    /// Whether to compress messages. It never happens on this machine, where it saves nothing.
    pub compresses: bool,
    /// Makes IDs that no other request has.
    pub new_id: Box<dyn FnMut() -> String + Send>,
}

/// When to connect again. Each failure doubles the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    pub first: Duration,
    pub longest: Duration,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            first: Duration::from_millis(1500),
            longest: Duration::from_secs(30),
        }
    }
}

impl Retry {
    fn after(self, failures: u32) -> Duration {
        let factor = 2_u32.saturating_pow(failures);
        self.first.saturating_mul(factor).min(self.longest)
    }
}

impl Settings {
    pub fn new(
        address: Address,
        introduction: Introduction,
        new_id: impl FnMut() -> String + Send + 'static,
    ) -> Self {
        Self {
            address,
            introduction,
            server_id: None,
            retry: Retry::default(),
            connect_patience: Duration::from_secs(15),
            checks_regularly: true,
            compresses: true,
            new_id: Box::new(new_id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Idle,
    /// How many attempts failed since it was last connected.
    Connecting {
        failures: u32,
    },
    Connected,
    Disconnected {
        reason: Option<String>,
        /// On the wall clock. `None` if it stays down until somebody asks for it.
        retry_at: Option<Duration>,
    },
    /// For good.
    Closed,
}

impl State {
    fn name(&self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Connecting { .. } => "connecting",
            Self::Connected => "connected",
            Self::Disconnected { .. } => "disconnected",
            Self::Closed => "disposed",
        }
    }
}

/// One WebSocket. What an earlier one still has to say is not heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SocketId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct QuestionId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SubscriptionId(u64);

/// Something to do, or to know.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Open a WebSocket to the address in the settings.
    Open(SocketId),
    /// Send a frame, after all earlier ones for this socket.
    Send(SocketId, Frame),
    /// Close it, and still report when it has closed.
    Close {
        socket: SocketId,
        code: u16,
        reason: &'static str,
    },

    State(State),
    /// The connection does not hold any more. This comes before all that fails because of it.
    Interrupted,
    /// How it went after [`Connection::connect`]. Later losses do not come here.
    Settled(Result<(), Failure>),
    /// Every message, also those that answer a request or belong to a subscription.
    Message(Arc<SessionOutboundMessage>),
    /// Bytes of a terminal or a diff.
    Bytes(Vec<u8>),
    /// What came of [`Connection::read_file`].
    File(QuestionId, Result<Read, Failure>),
    Answer(QuestionId, Result<Arc<SessionOutboundMessage>, Failure>),
    /// The state from which the updates go on. It comes again after each lost connection.
    Snapshot(SubscriptionId, Arc<SessionOutboundMessage>),
    Update(SubscriptionId, Arc<SessionOutboundMessage>),
    /// The daemon did not grant it, and will not be asked again.
    Refused(SubscriptionId, Failure),
    Measured(MeasurementId, Result<Duration, Failure>),
    /// For the log: something from the daemon could not be read in full.
    Unreadable(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Due {
    /// The daemon had enough time to take the client in.
    Handshake,
    /// No reason followed an error without one.
    NoReason,
    Retry,
    Liveness(liveness::Timer),
    Answer(QuestionId),
    Queue(QuestionId),
}

impl From<liveness::Timer> for Due {
    fn from(timer: liveness::Timer) -> Self {
        Self::Liveness(timer)
    }
}

#[derive(Debug)]
struct Waiting {
    request: RequestId,
    name: &'static str,
    answer: &'static str,
    patience: Option<Duration>,
    sent: bool,
    asker: Asker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asker {
    Caller,
    /// To read a file.
    Reader,
    /// To begin a subscription.
    Subscription(SubscriptionId),
    /// To end one.
    Release(SocketId),
}

#[derive(Debug)]
struct Subscription {
    question: Question,
    status: Status,
    /// Nobody wants it any more, but the daemon is still about to grant it.
    released: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Status {
    Asleep,
    Asked,
    /// Under the daemon's name for it.
    Live(String),
}

#[derive(Debug)]
struct Socket {
    id: SocketId,
    wire: Wire,
    /// It broke the rules and is about to close, so nothing more is read.
    broken: bool,
    closed: bool,
}

pub struct Connection {
    settings: Settings,
    state: State,
    reconnects: bool,
    /// Somebody waits for [`Effect::Settled`].
    awaited: bool,
    socket: Option<Socket>,
    sockets: u64,
    /// When the running attempt began, until it fails or succeeds.
    attempt: Option<Moment>,
    failures: u32,
    last_error: Option<String>,
    /// The daemon let the app in, and did not refuse it since.
    was_let_in: bool,
    rejection: Option<Rejection>,
    server: Option<ServerInfo>,
    liveness: Liveness,
    timers: Timers<Due>,
    questions: BTreeMap<QuestionId, Waiting>,
    next_question: u64,
    /// Set until the queue is sent.
    taken_in_at: Option<Moment>,
    queue: Vec<(QuestionId, SessionInboundMessage)>,
    uploads: Uploads,
    downloads: Downloads,
    subscriptions: BTreeMap<SubscriptionId, Subscription>,
    next_subscription: u64,
    routes: HashMap<String, SubscriptionId>,
    effects: VecDeque<Effect>,
}

/// What is asked from outside.
impl Connection {
    pub fn new(settings: Settings) -> Self {
        Self {
            liveness: Liveness::new(settings.checks_regularly),
            settings,
            state: State::Idle,
            reconnects: true,
            awaited: false,
            socket: None,
            sockets: 0,
            attempt: None,
            failures: 0,
            last_error: None,
            was_let_in: false,
            rejection: None,
            server: None,
            timers: Timers::default(),
            questions: BTreeMap::new(),
            next_question: 0,
            taken_in_at: None,
            queue: vec![],
            uploads: Uploads::default(),
            downloads: Downloads::default(),
            subscriptions: BTreeMap::new(),
            next_subscription: 0,
            routes: HashMap::new(),
            effects: VecDeque::new(),
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// What the daemon said about itself, while connected.
    pub fn server(&self) -> Option<&ServerInfo> {
        self.server.as_ref()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Names the daemon with [`Settings::server_id`], once it is known.
    pub fn expect(&mut self, server_id: String) {
        self.settings.server_id = Some(server_id);
    }

    /// Why the daemon does not take this client. It will not connect again by itself.
    pub fn rejection(&self) -> Option<&Rejection> {
        self.rejection.as_ref()
    }

    /// How long the daemon took to answer the last regular check.
    pub fn round_trip(&self) -> Option<Duration> {
        self.liveness.round_trip()
    }

    pub fn next_effect(&mut self) -> Option<Effect> {
        if self.effects.is_empty()
            && let Some(now) = self.taken_in_at.take()
        {
            self.send_queue(now);
        }
        self.effects.pop_front()
    }

    /// When to call [`Connection::tick`], on the steady clock.
    pub fn wake_at(&self) -> Option<Duration> {
        self.timers.next()
    }

    /// Connects, and tells in [`Effect::Settled`] how it went. Failures only count there if
    /// nothing tries again. Until then, connecting once more changes nothing.
    pub fn connect(&mut self, now: Moment) {
        match self.state {
            State::Closed => self
                .effects
                .push_back(Effect::Settled(Err(Failure::Closed))),
            State::Connected => self.effects.push_back(Effect::Settled(Ok(()))),
            State::Connecting { .. } => self.awaited = true,
            State::Idle | State::Disconnected { .. } => {
                if std::mem::replace(&mut self.awaited, true) {
                    return;
                }
                self.open(now, "Reconnecting");
            }
        }
    }

    /// The user came back to the app. A connection may have died meanwhile without a word, and
    /// failures from that time should not make the user wait.
    pub fn came_to_front(&mut self, now: Moment) {
        match self.state {
            State::Closed => {}
            State::Connected => {
                let next = self.liveness.came_to_front(now, &mut self.timers);
                self.go_on(now, next);
            }
            State::Connecting { .. } => {
                self.failures = 0;
                let age = self
                    .attempt
                    .map(|began| now.wall.saturating_sub(began.wall));
                if self.reconnects && age.is_some_and(|age| age >= STALE_ATTEMPT) {
                    self.open(now, "Stale connection attempt");
                }
            }
            State::Idle | State::Disconnected { .. } => {
                self.failures = 0;
                self.awaited = true;
                self.open(now, "Reconnecting");
            }
        }
    }

    /// A name for a socket that is opened aside, for [`Connection::take_over`].
    pub fn reserve(&mut self) -> SocketId {
        self.sockets += 1;
        SocketId(self.sockets - 1)
    }

    /// Goes another way to the same daemon from now on. `socket` is open there already, so only the
    /// hello is missing.
    pub fn take_over(&mut self, now: Moment, address: Address, socket: SocketId) {
        if self.state == State::Closed {
            self.effects.push_back(Effect::Close {
                socket,
                code: 1000,
                reason: "Client closed",
            });
            return;
        }
        self.settings.address = address;
        self.failures = 0;
        self.replace_socket(now, socket, "Reconnecting");
        self.opened(socket);
    }

    /// The one in use, open or not.
    pub fn socket(&self) -> Option<SocketId> {
        self.socket.as_ref().map(|socket| socket.id)
    }

    /// Whether to connect again by itself after a loss.
    pub fn set_reconnects(&mut self, reconnects: bool) {
        self.reconnects = reconnects;
        if !reconnects {
            self.timers.cancel(&Due::Retry);
        }
    }

    pub fn close(&mut self) {
        if self.state == State::Closed {
            return;
        }
        self.settle(Err(Failure::Closed));
        self.timers.cancel(&Due::Retry);
        self.drop_socket(1000, "Client closed");
        self.fail_all(|_| Failure::Closed);
        self.subscriptions.clear();
        self.server = None;
        self.set_state(State::Closed);
    }

    /// Asks the daemon. The answer comes as [`Effect::Answer`].
    pub fn ask(&mut self, now: Moment, question: impl Into<Question>) -> QuestionId {
        self.ask_for(now, &question.into(), Asker::Caller)
    }

    /// Stops waiting for an answer. The daemon still does what it was asked.
    pub fn forget(&mut self, question: QuestionId) {
        self.finish(question);
    }

    /// Sends a file, which the daemon then keeps for a prompt. The answer comes once it has all of
    /// it. Until then, call [`Connection::send_piece`] whenever the socket has room.
    pub fn upload(&mut self, now: Moment, file: &File) -> QuestionId {
        let modified_at = Time::from(now.wall).to_string();
        let about = upload::about(file, &modified_at);
        let id = self.ask(
            now,
            FileUploadRequest {
                r#type: FileUploadRequestType::FileUploadRequest,
                file_name: file.name.clone(),
                mime_type: file.mime.clone(),
                size: i64::try_from(file.bytes.len()).unwrap_or(i64::MAX),
                modified_at,
                request_id: String::new(),
            },
        );
        if self.questions.contains_key(&id) {
            match about {
                Ok(about) => self.uploads.add(id, about, file.bytes.clone()),
                Err(upload::NameTooLong) => {
                    self.finish(id);
                    let failure = Failure::NotAsked("FileBegin metadata is too long".into());
                    self.effects.push_back(Effect::Answer(id, Err(failure)));
                }
            }
        }
        id
    }

    /// Reads a file of a workspace. [`Effect::File`] brings it.
    pub fn read_file(&mut self, now: Moment, wanted: ReadFile) -> QuestionId {
        let id = self.ask_for(now, &wanted.question(), Asker::Reader);
        if self.questions.contains_key(&id) {
            self.downloads.add(id, wanted);
        }
        id
    }

    /// Whether a part of a file waits for room in the socket.
    pub fn has_piece(&self) -> bool {
        self.next_upload().is_some()
    }

    /// Sends the next part of a file.
    pub fn send_piece(&mut self, now: Moment) {
        let Some((id, request)) = self.next_upload() else {
            return;
        };
        let Some(piece) = self.uploads.next(id, &request) else {
            return;
        };
        // A piece is far below the limit.
        let _ = self.send_frame(Frame::Binary(piece.bytes));
        if piece.is_last
            && let Some(waiting) = self.questions.get_mut(&id)
        {
            waiting.patience = Some(UPLOAD_PATIENCE);
            self.timers.set(now, UPLOAD_PATIENCE, Due::Answer(id));
        }
    }

    /// Files go one after the other. One whose request waits for the connection has to wait too.
    fn next_upload(&self) -> Option<(QuestionId, String)> {
        self.uploads.questions().find_map(|id| {
            let waiting = self.questions.get(&id).filter(|waiting| waiting.sent)?;
            Some((id, waiting.request.to_string()))
        })
    }

    /// Tells the daemon something that has no answer.
    pub fn tell(&mut self, message: SessionInboundMessage) -> Result<(), Failure> {
        self.require_connection()?;
        Ok(self.send(&in_session(message))?)
    }

    /// Sends bytes of a terminal or a file.
    pub fn send_bytes(&mut self, bytes: Vec<u8>) -> Result<(), Failure> {
        self.require_connection()?;
        Ok(self.send_frame(Frame::Binary(bytes))?)
    }

    /// Asks for a state and its updates, and asks again whenever the connection is back.
    pub fn subscribe(&mut self, now: Moment, question: impl Into<Question>) -> SubscriptionId {
        let id = SubscriptionId(self.next_subscription);
        self.next_subscription += 1;
        self.subscriptions.insert(
            id,
            Subscription {
                question: question.into(),
                status: Status::Asleep,
                released: false,
            },
        );
        self.start_subscriptions(now);
        id
    }

    /// Ends a subscription. Nothing more comes for it.
    pub fn unsubscribe(&mut self, now: Moment, id: SubscriptionId) {
        let Some(subscription) = self.subscriptions.get_mut(&id) else {
            return;
        };
        if subscription.status == Status::Asked {
            // The daemon's name for it is not known before the answer.
            subscription.released = true;
        } else if let Some(Status::Live(name)) =
            self.subscriptions.remove(&id).map(|found| found.status)
        {
            self.release(now, name);
        }
    }

    /// Measures how long the daemon takes to answer. It never ends the connection.
    pub fn measure(&mut self, now: Moment, patience: Duration) -> Result<MeasurementId, Failure> {
        self.require_connection()?;
        let (id, next) = self.liveness.measure(now, &mut self.timers, patience);
        self.go_on(now, next);
        Ok(id)
    }
}

/// What the WebSocket and the clock report.
impl Connection {
    pub fn opened(&mut self, socket: SocketId) {
        if !self.is_current(socket) {
            return;
        }
        self.timers.cancel(&Due::NoReason);
        self.last_error = None;
        let hello = self.settings.introduction.message(self.compresses());
        // A hello is far below the limit.
        let _ = self.send(&hello);
    }

    pub fn received(&mut self, now: Moment, socket: SocketId, frame: Frame) {
        let Some(current) = self.socket.as_mut().filter(|one| one.id == socket) else {
            return;
        };
        if current.broken {
            return;
        }
        match current.wire.take(frame) {
            Err(malformed) => {
                current.broken = true;
                self.effects.push_back(Effect::Close {
                    socket,
                    code: 4003,
                    reason: "Invalid frame transport",
                });
                self.effects
                    .push_back(Effect::Unreadable(malformed.to_string()));
            }
            Ok(message) => {
                self.liveness.heard();
                match message {
                    Some(Frame::Text(json)) => self.read(now, &json),
                    Some(Frame::Binary(bytes)) => self.read_bytes(bytes),
                    None => {}
                }
            }
        }
    }

    /// The WebSocket reported an error. Its close may still follow.
    pub fn failed(&mut self, now: Moment, socket: SocketId, reason: Option<&str>) {
        if !self.is_current(socket) {
            return;
        }
        self.end_attempt();
        if let Some(reason) = reason.map(str::trim).filter(|reason| !reason.is_empty()) {
            self.timers.cancel(&Due::NoReason);
            self.lose(now, reason, false);
        } else {
            self.last_error
                .get_or_insert_with(|| "Transport error".into());
            if !self.timers.is_set(&Due::NoReason) {
                self.timers.set(now, REASON_MAY_FOLLOW, Due::NoReason);
            }
        }
    }

    pub fn closed(&mut self, now: Moment, socket: SocketId, code: Option<u16>, reason: &str) {
        let Some(current) = self.socket.as_mut().filter(|one| one.id == socket) else {
            return;
        };
        current.closed = true;
        self.timers.cancel(&Due::NoReason);
        let reason = reason.trim();
        if self.rejection.is_none() {
            self.rejection = Rejection::from_close(code, reason);
        }
        let insecure = code == Some(INSECURE);
        if insecure {
            self.set_reconnects(false);
        }
        // An error already set the time for the next attempt.
        if self.timers.is_set(&Due::Retry) && self.rejection.is_none() {
            return;
        }
        let reason = match (&self.rejection, code) {
            (Some(rejection), _) => rejection.describe(),
            _ if insecure => {
                let reason = if reason.is_empty() {
                    "protected mode unavailable"
                } else {
                    reason
                };
                format!("Endpoint security handshake failed: {reason}")
            }
            _ if !reason.is_empty() => reason.to_owned(),
            (None, Some(code)) => format!("Transport closed (code {code})"),
            (None, None) => "Transport closed".to_owned(),
        };
        self.lose(now, &reason, false);
    }

    /// Does the first thing that is due. [`Connection::wake_at`] tells of the next one.
    pub fn tick(&mut self, now: Moment) {
        if let Some(due) = self.timers.take_due(now) {
            match due {
                Due::Handshake => {
                    self.drop_socket(1001, "Connection timed out");
                    self.lose(now, "Connection timed out", false);
                }
                Due::NoReason => {
                    if matches!(self.state, State::Connected | State::Connecting { .. }) {
                        self.lose(now, "Transport error", false);
                    }
                }
                Due::Retry => self.open(now, "Reconnecting"),
                Due::Liveness(liveness::Timer::Check) => {
                    let next = self.liveness.check(now, &mut self.timers);
                    self.go_on(now, next);
                }
                Due::Liveness(liveness::Timer::Silence) => {
                    let next = self.liveness.silence(now, &mut self.timers);
                    self.go_on(now, next);
                }
                Due::Liveness(liveness::Timer::Measurement(id)) => {
                    if let Some(patience) = self.liveness.too_slow(id) {
                        let failure = Failure::TimedOut(format!(
                            "Latency measurement timed out ({}ms)",
                            patience.as_millis()
                        ));
                        self.effects.push_back(Effect::Measured(id, Err(failure)));
                    }
                }
                Due::Answer(id) => {
                    if let Some(waiting) = self.finish(id) {
                        let failure = Failure::TimedOut(format!(
                            "No response to {} after {}ms",
                            waiting.name,
                            waiting.patience.unwrap_or_default().as_millis()
                        ));
                        self.unanswered(now, id, waiting.asker, failure);
                    }
                }
                Due::Queue(id) => {
                    self.queue.retain(|(queued, _)| *queued != id);
                    if let Some(waiting) = self.finish(id) {
                        let failure = "Timed out waiting for connection to send message";
                        let failure = Failure::TimedOut(failure.into());
                        self.unanswered(now, id, waiting.asker, failure);
                    }
                }
            }
        }
    }
}

/// Opening and losing sockets.
impl Connection {
    fn is_current(&self, socket: SocketId) -> bool {
        self.socket.as_ref().is_some_and(|one| one.id == socket)
    }

    fn compresses(&self) -> bool {
        self.settings.compresses && !self.settings.address.is_local()
    }

    fn set_state(&mut self, state: State) {
        self.state = state.clone();
        self.effects.push_back(Effect::State(state));
    }

    fn settle(&mut self, result: Result<(), Failure>) {
        if std::mem::take(&mut self.awaited) {
            self.effects.push_back(Effect::Settled(result));
        }
    }

    fn end_attempt(&mut self) {
        self.attempt = None;
        self.timers.cancel(&Due::Handshake);
    }

    /// Opens a socket in place of any other. Requests that wait for the connection stay.
    fn open(&mut self, now: Moment, reason: &'static str) {
        let id = self.reserve();
        self.replace_socket(now, id, reason);
        self.effects.push_back(Effect::Open(id));
    }

    fn replace_socket(&mut self, now: Moment, id: SocketId, reason: &'static str) {
        self.timers.cancel(&Due::Retry);
        self.drop_socket(1001, reason);
        self.effects.push_back(Effect::Interrupted);
        self.server = None;
        self.rejection = None;
        self.attempt = Some(now);
        self.set_state(State::Connecting {
            failures: self.failures,
        });
        self.socket = Some(Socket {
            id,
            wire: Wire::new(Limits::of(&self.settings.address)),
            broken: false,
            closed: false,
        });
        let patience = self.settings.connect_patience;
        self.timers.set(now, patience, Due::Handshake);
    }

    fn drop_socket(&mut self, code: u16, reason: &'static str) {
        self.end_attempt();
        self.timers.cancel(&Due::NoReason);
        if let Some(Socket {
            id: socket, closed, ..
        }) = self.socket.take()
            && !closed
        {
            self.effects.push_back(Effect::Close {
                socket,
                code,
                reason,
            });
        }
    }

    /// The connection is gone. Everything that waits has failed, and the next attempt gets a time.
    fn lose(&mut self, now: Moment, reason: &str, at_once: bool) {
        self.end_attempt();
        self.timers.cancel(&Due::Retry);
        self.last_error = Some(reason.to_owned());
        let releases = self.releases();
        self.effects.push_back(Effect::Interrupted);
        self.fail_all(|sent| Failure::Lost {
            reason: reason.to_owned(),
            sent,
        });
        self.server = None;
        if self.rejection.is_some() {
            self.was_let_in = false;
            self.set_reconnects(false);
        }
        let wait = self.settings.retry.after(self.failures);
        self.set_state(State::Disconnected {
            reason: Some(reason.to_owned()),
            retry_at: self.reconnects.then(|| now.wall + wait),
        });
        if !self.reconnects {
            self.settle(Err(match &self.rejection {
                Some(rejection) => rejection.clone().into(),
                None => Failure::Lost {
                    reason: reason.to_owned(),
                    sent: false,
                },
            }));
        } else if at_once {
            self.open(now, "Reconnecting");
        } else {
            self.failures += 1;
            self.timers.set(now, wait, Due::Retry);
        }
        // Paseo takes this for a failure of its own, which hides the reason and doubles the wait.
        if releases && !at_once && self.socket.is_some() {
            self.drop_socket(1001, RELEASE_FAILED);
            self.lose(now, RELEASE_FAILED, false);
        }
    }

    /// Whether the end of a subscription waits for the daemon's word.
    fn releases(&self) -> bool {
        let mut askers = self.questions.values().map(|waiting| waiting.asker);
        askers.any(|asker| matches!(asker, Asker::Release(socket) if self.is_current(socket)))
    }

    fn fail_all(&mut self, failure: impl Fn(bool) -> Failure) {
        self.taken_in_at = None;
        self.uploads.clear();
        self.downloads.clear();
        for (id, _) in self.queue.drain(..) {
            self.timers.cancel(&Due::Queue(id));
        }
        for (id, waiting) in std::mem::take(&mut self.questions) {
            self.timers.cancel(&Due::Answer(id));
            let failure = failure(waiting.sent);
            match waiting.asker {
                Asker::Caller => self.effects.push_back(Effect::Answer(id, Err(failure))),
                Asker::Reader => self.effects.push_back(Effect::File(id, Err(failure))),
                Asker::Subscription(_) | Asker::Release(_) => {}
            }
        }
        for id in self.liveness.disconnected(&mut self.timers) {
            let failure = failure(false);
            self.effects.push_back(Effect::Measured(id, Err(failure)));
        }
        self.routes.clear();
        self.subscriptions.retain(|_, one| !one.released);
        for subscription in self.subscriptions.values_mut() {
            subscription.status = Status::Asleep;
        }
    }

    fn go_on(&mut self, now: Moment, next: Next) {
        match next {
            Next::Nothing => {}
            Next::SendPing => {
                let ping = ClientFrame::Ping(Box::new(WSPingMessage {
                    r#type: WSPingMessageType::Ping,
                }));
                // A ping is far below the limit.
                let _ = self.send(&ping);
            }
            Next::GiveUp { patience, at_once } => {
                self.drop_socket(1001, "Liveness check timed out");
                let reason = format!("Liveness check timed out ({}ms)", patience.as_millis());
                self.lose(now, &reason, at_once);
            }
        }
    }
}

/// Requests and subscriptions.
impl Connection {
    fn require_connection(&self) -> Result<(), Failure> {
        if self.state == State::Connected {
            return Ok(());
        }
        Err(Failure::Lost {
            reason: format!("Transport not connected (status: {})", self.state.name()),
            sent: false,
        })
    }

    fn send(&mut self, message: &ClientFrame) -> Result<(), TooLarge> {
        let json = encode(message).expect("protocol messages are JSON");
        self.send_frame(Frame::Text(json))
    }

    fn send_frame(&mut self, message: Frame) -> Result<(), TooLarge> {
        if let Some(socket) = &self.socket {
            let id = socket.id;
            let frames = socket.wire.pack(message)?;
            let frames = frames.into_iter().map(|frame| Effect::Send(id, frame));
            self.effects.extend(frames);
        }
        Ok(())
    }

    fn ask_for(&mut self, now: Moment, question: &Question, asker: Asker) -> QuestionId {
        let new_id = || RequestId((self.settings.new_id)());
        let request = question.id.clone().unwrap_or_else(new_id);
        let message = question.message(&request);
        let waiting = Waiting {
            request,
            name: question.name,
            answer: question.answer,
            patience: question.patience,
            sent: false,
            asker,
        };
        let id = QuestionId(self.next_question);
        self.next_question += 1;
        if let Some(patience) = waiting.patience {
            self.timers.set(now, patience, Due::Answer(id));
        }
        self.questions.insert(id, waiting);
        match self.state {
            State::Connected => self.submit(now, id, message),
            State::Connecting { .. } => {
                self.timers.set(now, QUEUE_PATIENCE, Due::Queue(id));
                self.queue.push((id, message));
            }
            State::Idle | State::Disconnected { .. } | State::Closed => {
                self.finish(id);
                let failure = Failure::Lost {
                    reason: "Transport not connected".into(),
                    sent: false,
                };
                self.unanswered(now, id, asker, failure);
            }
        }
        id
    }

    /// Sends a request. Like Paseo, it also sends one that waited in the queue for longer than
    /// anybody waits for its answer.
    fn submit(&mut self, now: Moment, id: QuestionId, message: SessionInboundMessage) {
        match self.send(&in_session(message)) {
            Ok(()) => {
                if let Some(waiting) = self.questions.get_mut(&id) {
                    waiting.sent = true;
                }
            }
            Err(too_large) => {
                if let Some(waiting) = self.finish(id) {
                    self.unanswered(now, id, waiting.asker, too_large.into());
                }
            }
        }
    }

    /// Nobody waits for it any more.
    fn finish(&mut self, id: QuestionId) -> Option<Waiting> {
        self.timers.cancel(&Due::Answer(id));
        self.uploads.remove(id);
        self.downloads.remove(id);
        self.questions.remove(&id)
    }

    fn unanswered(&mut self, now: Moment, id: QuestionId, asker: Asker, failure: Failure) {
        match asker {
            Asker::Caller => self.effects.push_back(Effect::Answer(id, Err(failure))),
            Asker::Reader => self.effects.push_back(Effect::File(id, Err(failure))),
            Asker::Subscription(subscription) => {
                // Unless the daemon said no, it may have granted it. Only a new connection makes
                // sure that nothing is left of it.
                let unclear = !matches!(failure, Failure::Refused { .. });
                let released = self.subscriptions.remove(&subscription);
                if released.is_some_and(|one| !one.released) {
                    self.effects
                        .push_back(Effect::Refused(subscription, failure));
                }
                if unclear {
                    self.start_over(now, "Subscription request failed");
                }
            }
            Asker::Release(socket) => {
                if self.is_current(socket) {
                    self.start_over(now, RELEASE_FAILED);
                }
            }
        }
    }

    fn start_over(&mut self, now: Moment, reason: &'static str) {
        if self.state == State::Connected {
            self.drop_socket(1001, reason);
            self.lose(now, reason, false);
        }
    }

    fn start_subscriptions(&mut self, now: Moment) {
        if self.state != State::Connected {
            return;
        }
        let ids: Vec<_> = self.subscriptions.keys().copied().collect();
        for id in ids {
            if let Some(one) = self.subscriptions.get_mut(&id)
                && one.status == Status::Asleep
            {
                one.status = Status::Asked;
                let question = one.question.clone();
                self.ask_for(now, &question, Asker::Subscription(id));
            }
        }
    }

    fn release(&mut self, now: Moment, name: String) {
        self.routes.remove(&name);
        if let (State::Connected, Some(socket)) = (&self.state, &self.socket) {
            let release = SubscriptionReleaseRequest {
                r#type: SubscriptionReleaseRequestType::SubscriptionReleaseRequest,
                request_id: String::new(),
                subscription_id: name,
            };
            let asker = Asker::Release(socket.id);
            self.ask_for(now, &release.into(), asker);
        }
    }
}

/// What the daemon says.
impl Connection {
    fn read(&mut self, now: Moment, json: &str) {
        let json = from_wire(json);
        let decoded = match decode::<DaemonFrame>(&json) {
            Ok(decoded) => decoded,
            Err(DecodeError::Syntax(_)) => return,
            Err(error) => {
                let label = Label::read(&json).unwrap_or_default();
                self.effects
                    .push_back(Effect::Unreadable(format!("{}: {error}", label.kind)));
                if label.is_answer()
                    && let Some(id) = self.asked(label.request.as_deref())
                    && let Some(waiting) = self.finish(id)
                {
                    self.unanswered(now, id, waiting.asker, Failure::Broken(label.kind));
                }
                return;
            }
        };
        if !decoded.skipped.is_empty() {
            let skipped = decoded.skipped.join(", ");
            self.effects
                .push_back(Effect::Unreadable(format!("Skipped unknown {skipped}")));
        }
        match decoded.message {
            DaemonFrame::Pong(_) => {
                for (id, took) in self.liveness.answered(now, &mut self.timers) {
                    self.effects.push_back(Effect::Measured(id, Ok(took)));
                }
            }
            DaemonFrame::HelloRejected(said) => {
                let accepts = said.accepts.unwrap_or_default();
                let rejection = Rejection::new(&said.reason, &accepts, said.message.as_deref());
                self.last_error = Some(rejection.describe());
                self.rejection = Some(rejection);
            }
            DaemonFrame::Session(session) => {
                let label = Label::read(&json).unwrap_or_default();
                self.hear(now, session.message, &label);
            }
        }
    }

    fn hear(&mut self, now: Moment, message: SessionOutboundMessage, label: &Label) {
        if let SessionOutboundMessage::Status(status) = &message
            && let Some(server) = ServerInfo::read(&status.payload.status, &status.payload.extra)
        {
            self.taken_in(now, server);
        }
        let message = Arc::new(message);
        self.effects.push_back(Effect::Message(message.clone()));

        let mut is_snapshot = false;
        if let Some(id) = self.asked(label.request.as_deref()) {
            let refused = match &*message {
                SessionOutboundMessage::RpcError(refusal) => Some(Failure::Refused {
                    error: refusal.payload.error.clone(),
                    code: refusal.payload.code.clone(),
                    request: refusal.payload.request_type.clone(),
                    in_answer: false,
                }),
                _ => None,
            };
            let answers = self
                .questions
                .get(&id)
                .is_some_and(|waiting| waiting.answer == label.kind);
            // Finishing forgets which revision the reader has.
            let read = match &*message {
                SessionOutboundMessage::FileExplorerResponse(answer) => {
                    self.downloads.answered(id, &answer.payload)
                }
                _ => None,
            };
            if (refused.is_some() || answers)
                && let Some(waiting) = self.finish(id)
            {
                match (refused, waiting.asker) {
                    (Some(failure), asker) => self.unanswered(now, id, asker, failure),
                    (None, Asker::Caller) => {
                        let answer = Effect::Answer(id, Ok(message.clone()));
                        self.effects.push_back(answer);
                    }
                    (None, Asker::Reader) => {
                        let read = read.expect("only this answers one who reads");
                        self.effects.push_back(Effect::File(id, read));
                    }
                    (None, Asker::Release(_)) => {}
                    (None, Asker::Subscription(subscription)) => {
                        is_snapshot = true;
                        self.granted(now, id, subscription, &message, label, waiting.name);
                    }
                }
            }
        }
        if let Some(name) = label.subscription.as_deref().filter(|_| !is_snapshot)
            && let Some(id) = self.routes.get(name)
        {
            self.effects.push_back(Effect::Update(*id, message));
        }
    }

    fn read_bytes(&mut self, bytes: Vec<u8>) {
        let Some(piece) = files::Piece::read(&bytes) else {
            return self.effects.push_back(Effect::Bytes(bytes));
        };
        if let Some(id) = self.asked(Some(&piece.request))
            && let Some(read) = self.downloads.take(id, piece.part)
        {
            self.finish(id);
            self.effects.push_back(Effect::File(id, read));
        }
    }

    fn asked(&self, request: Option<&str>) -> Option<QuestionId> {
        let request = request?;
        let mut questions = self.questions.iter();
        let (id, _) = questions.find(|(_, waiting)| waiting.request.0 == request)?;
        Some(*id)
    }

    fn granted(
        &mut self,
        now: Moment,
        question: QuestionId,
        id: SubscriptionId,
        message: &Arc<SessionOutboundMessage>,
        label: &Label,
        name: &'static str,
    ) {
        let asker = Asker::Subscription(id);
        if let Some(error) = &label.error {
            let failure = Failure::Refused {
                error: error.clone(),
                code: None,
                request: Some(name.into()),
                in_answer: true,
            };
            return self.unanswered(now, question, asker, failure);
        }
        let Some(granted) = label.subscription.as_ref().filter(|name| !name.is_empty()) else {
            let failure = Failure::Broken(label.kind.clone());
            return self.unanswered(now, question, asker, failure);
        };
        let Some(subscription) = self.subscriptions.get_mut(&id) else {
            return;
        };
        if subscription.released {
            self.subscriptions.remove(&id);
            return self.release(now, granted.clone());
        }
        subscription.status = Status::Live(granted.clone());
        self.routes.insert(granted.clone(), id);
        self.effects
            .push_back(Effect::Snapshot(id, message.clone()));
    }

    /// The daemon said who it is, which makes the connection usable.
    fn taken_in(&mut self, now: Moment, server: ServerInfo) {
        // As in Paseo, nobody looks again when the connection only broke off.
        let expected = self
            .settings
            .server_id
            .as_ref()
            .filter(|_| !self.was_let_in);
        if let Some(expected) = expected.filter(|expected| **expected != server.server_id) {
            let reason = format!(
                "Connection resolved to {}, expected {expected}.",
                server.server_id
            );
            self.drop_socket(1000, "Client closed");
            return self.lose(now, &reason, false);
        }
        let agreed = Agreed {
            chunks: server.can("binaryChunkingV1"),
            compressed: server.compresses() && self.compresses(),
        };
        if let Some(socket) = &mut self.socket {
            socket.wire.agreed = agreed;
        }
        self.server = Some(server);
        self.was_let_in = true;
        if !matches!(self.state, State::Connecting { .. }) {
            return;
        }
        self.end_attempt();
        self.failures = 0;
        self.set_state(State::Connected);
        self.liveness.connected(now, &mut self.timers);
        self.start_subscriptions(now);
        self.taken_in_at = Some(now);
    }

    /// Sends what waited for the connection, after all that others ask for once they hear of it.
    fn send_queue(&mut self, now: Moment) {
        for (id, message) in std::mem::take(&mut self.queue) {
            self.timers.cancel(&Due::Queue(id));
            self.submit(now, id, message);
        }
        self.settle(Ok(()));
    }
}
