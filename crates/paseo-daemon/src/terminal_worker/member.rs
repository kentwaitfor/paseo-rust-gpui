//! A worker, as the daemon sees it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use paseo_terminals::{Id, News};
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{Instant, sleep, sleep_until, timeout};

use super::frames;
use super::link::{Link, PATIENCE};
use super::messages::{Asked, Known, Number, Reply, Request, Said};
use super::owner::{self, Worker};
use super::reaper::reap;
use super::record::{ProcessId, Record, path_of};

/// How long a worker may take for a request.
const LIMIT: Duration = Duration::from_secs(10);
/// How long one try to connect again takes, and the pause after it.
const LIMIT_OF_TRY: Duration = Duration::from_millis(500);
const PAUSE: Duration = Duration::from_millis(100);

/// What a worker tells about its terminals.
pub enum Heard {
    News(News),
    /// All of its terminals. The daemon has just connected and can have missed anything before.
    All(Vec<Known>),
    /// The worker is gone, and so are its terminals.
    Lost,
}

/// Hears it in order. The worker's other news wait for this.
pub type Hear = Arc<dyn Fn(&Arc<Member>, Heard) + Send + Sync>;

/// A request without an answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unanswered {
    #[error("Terminal worker is not running")]
    Gone,
    #[error("Terminal worker connection closed")]
    Closed,
    #[error("Terminal worker request timed out: {0}")]
    Late(&'static str),
    /// The worker's own words.
    #[error("{0}")]
    Refused(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Connected,
    Connecting,
    /// The worker is gone, or not the daemon's any more.
    Over,
}

pub struct Member {
    home: PathBuf,
    record: Record,
    requests: mpsc::UnboundedSender<(Request, Option<Answer>)>,
    hear: Hear,
    /// Set once the daemon lets go of the worker.
    leaving: watch::Sender<Option<Leave>>,
    state: watch::Sender<State>,
    terminals: watch::Sender<HashSet<Id>>,
}

type Answer = oneshot::Sender<Result<Reply, Unanswered>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    Now,
    /// When all requests are answered.
    AfterAnswers,
}

impl Member {
    /// Connects to a worker and hears about all of its terminals.
    pub async fn connect(home: PathBuf, record: Record, hear: Hear) -> io::Result<Arc<Self>> {
        let link = Link::open(&record, PATIENCE).await?;
        let (requests, asked) = mpsc::unbounded_channel();
        let member = Arc::new(Self {
            home,
            record,
            requests,
            hear,
            leaving: watch::Sender::new(None),
            state: watch::Sender::new(State::Connecting),
            terminals: watch::Sender::default(),
        });
        tokio::spawn(Arc::clone(&member).follow(link, asked));
        match timeout(LIMIT, member.is_ready()).await {
            Ok(true) => Ok(member),
            Ok(false) => Err(io::Error::other(Unanswered::Gone)),
            Err(_) => {
                member.leaving.send_replace(Some(Leave::Now));
                Err(io::Error::other(Unanswered::Late(Request::All.name())))
            }
        }
    }

    pub fn pid(&self) -> ProcessId {
        self.record.pid
    }

    /// Nobody waits for what comes of it.
    pub fn tell(&self, request: Request) {
        let _ = self.requests.send((request, None));
    }

    pub async fn ask(&self, request: Request) -> Result<Reply, Unanswered> {
        let (sender, answer) = oneshot::channel();
        self.requests
            .send((request, Some(sender)))
            .map_err(|_| Unanswered::Gone)?;
        answer.await.unwrap_or(Err(Unanswered::Gone))
    }

    /// Waits while the connection is broken. `false` if the worker is over.
    pub async fn is_ready(&self) -> bool {
        let mut state = self.state.subscribe();
        let state = state.wait_for(|state| *state != State::Connecting).await;
        state.is_ok_and(|state| *state == State::Connected)
    }

    /// Returns when it has no terminals.
    pub async fn is_empty(&self) {
        let mut terminals = self.terminals.subscribe();
        let _ = terminals.wait_for(HashSet::is_empty).await;
    }

    /// Lets go of the worker. It keeps its terminals for the next daemon, or ends without any.
    pub async fn leave(&self, how: Leave) {
        self.leaving.send_replace(Some(how));
        let mut state = self.state.subscribe();
        let _ = state.wait_for(|state| *state == State::Over).await;
    }

    async fn follow(
        self: Arc<Self>,
        mut link: Link,
        mut asked: mpsc::UnboundedReceiver<(Request, Option<Answer>)>,
    ) {
        loop {
            let pending = Pending::default();
            let ended = self.talk(link, &mut asked, &pending).await;
            pending.fail_all(&Unanswered::Closed);
            if self.leaving.borrow().is_some() {
                break;
            }
            self.state.send_replace(State::Connecting);
            tracing::warn!(error = ?ended.err(), worker = %self.pid(), "the connection to a terminal worker broke");
            let mut leaving = self.leaving.subscribe();
            let again = tokio::select! {
                again = self.connect_again() => again,
                _ = leaving.wait_for(Option::is_some) => break,
            };
            match again {
                Some(again) => link = again,
                None => {
                    self.terminals.send_replace(HashSet::new());
                    (self.hear)(&self, Heard::Lost);
                    break;
                }
            }
        }
        // What waits gets its answer when the queue goes.
        self.state.send_replace(State::Over);
    }

    /// `None` if the worker is gone. What it left is cleaned up then.
    async fn connect_again(&self) -> Option<Link> {
        loop {
            match owner::worker(&self.record).await {
                Worker::Owned | Worker::Unknown(_) => {
                    match Link::open(&self.record, LIMIT_OF_TRY).await {
                        Ok(link) => return Some(link),
                        Err(_) => sleep(PAUSE).await,
                    }
                }
                Worker::Gone | Worker::Unrelated | Worker::Stranded | Worker::Unverified(_) => {
                    let own = [path_of(&self.home, self.pid())];
                    if let Err(error) = reap(&self.home, Duration::ZERO, Some(&own)).await {
                        tracing::warn!(%error, "what a terminal worker left may still run");
                    }
                    return None;
                }
            }
        }
    }

    /// Returns when the connection breaks or the daemon leaves.
    async fn talk(
        self: &Arc<Self>,
        Link { mut from, mut to }: Link,
        asked: &mut mpsc::UnboundedReceiver<(Request, Option<Answer>)>,
        pending: &Pending,
    ) -> io::Result<()> {
        let all = pending.add(Request::All.name(), None);
        let first = Asked {
            number: all,
            request: Request::All,
        };
        to.write_all(&frames::frame(&first)?).await?;
        let listen = async {
            while let Some(said) = frames::read::<Said>(&mut from).await? {
                match said {
                    Said::News(news) => match &news {
                        News::Opened { terminal, .. } => {
                            self.terminals.send_modify(|all| {
                                all.insert(terminal.id.clone());
                            });
                            (self.hear)(self, Heard::News(news));
                        }
                        News::Exited(id, _) => {
                            let id = id.clone();
                            (self.hear)(self, Heard::News(news));
                            self.terminals.send_modify(|all| {
                                all.remove(&id);
                            });
                        }
                        _ => (self.hear)(self, Heard::News(news)),
                    },
                    Said::Reply(number, Ok(Reply::All(known))) if number == all => {
                        pending.answer(number, Ok(Reply::Done));
                        let ids = known.iter().map(|one| one.listed.terminal.id.clone());
                        let ids = ids.collect();
                        (self.hear)(self, Heard::All(known));
                        self.terminals.send_replace(ids);
                        self.state.send_replace(State::Connected);
                    }
                    Said::Reply(number, reply) => {
                        pending.answer(number, reply.map_err(Unanswered::Refused));
                    }
                }
            }
            Err(io::Error::from(io::ErrorKind::UnexpectedEof))
        };
        let say = async {
            while let Some((request, answer)) = asked.recv().await {
                let number = pending.add(request.name(), answer);
                to.write_all(&frames::frame(&Asked { number, request })?)
                    .await?;
            }
            io::Result::Ok(())
        };
        let mut leaving = self.leaving.subscribe();
        let leave = async {
            let how = leaving.wait_for(Option::is_some).await.map(|how| *how);
            if matches!(how, Ok(Some(Leave::AfterAnswers))) {
                pending.is_empty().await;
            }
        };
        tokio::select! {
            ended = listen => ended,
            ended = say => ended,
            () = leave => Ok(()),
            () = pending.is_late(all) => Err(io::ErrorKind::TimedOut.into()),
        }
    }
}

/// The requests that the worker has not answered.
#[derive(Default)]
struct Pending {
    last: AtomicU64,
    answers: Mutex<HashMap<Number, (&'static str, Option<Answer>)>>,
    /// All have the same time, so the oldest is first.
    limits: Mutex<VecDeque<(Instant, Number)>>,
    count: watch::Sender<usize>,
}

impl Pending {
    fn add(&self, name: &'static str, answer: Option<Answer>) -> Number {
        let number = Number(self.last.fetch_add(1, Ordering::Relaxed));
        let mut answers = lock(&self.answers);
        answers.insert(number, (name, answer));
        lock(&self.limits).push_back((Instant::now() + LIMIT, number));
        self.count.send_replace(answers.len());
        number
    }

    fn answer(&self, number: Number, reply: Result<Reply, Unanswered>) {
        let mut answers = lock(&self.answers);
        let answer = answers.remove(&number).and_then(|(_, answer)| answer);
        self.count.send_replace(answers.len());
        drop(answers);
        if let Some(answer) = answer {
            let _ = answer.send(reply);
        }
    }

    fn fail_all(&self, why: &Unanswered) {
        for (_, answer) in std::mem::take(&mut *lock(&self.answers)).into_values() {
            if let Some(answer) = answer {
                let _ = answer.send(Err(why.clone()));
            }
        }
    }

    async fn is_empty(&self) {
        let mut count = self.count.subscribe();
        let _ = count.wait_for(|count| *count == 0).await;
    }

    /// Gives up requests whose time is over. Returns if `first` was one of them.
    async fn is_late(&self, first: Number) {
        loop {
            let oldest = lock(&self.limits).front().copied();
            let Some((limit, number)) = oldest else {
                // The next one cannot be late before this.
                sleep(LIMIT).await;
                continue;
            };
            sleep_until(limit).await;
            lock(&self.limits).pop_front();
            let name = lock(&self.answers).get(&number).map(|(name, _)| *name);
            let Some(name) = name else { continue };
            self.answer(number, Err(Unanswered::Late(name)));
            if number == first {
                return;
            }
        }
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}
