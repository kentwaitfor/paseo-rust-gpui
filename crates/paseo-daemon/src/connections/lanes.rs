//! Puts away and brings back each workspace one at a time, however many clients ask.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use tokio::sync::oneshot;

type Done<T> = Shared<BoxFuture<'static, T>>;
type Back = Result<(), String>;

/// How putting a workspace away ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended<T> {
    Away(T),
    /// Somebody wanted the workspace back. Its agents may be away since this time.
    Canceled(String),
    Failed(String),
}

/// Tells whoever puts a workspace away to stop at the next good moment.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn is_wanted(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// What brings a workspace back at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Return {
    /// Nothing, or it is over by now.
    Over,
    /// It waits until the workspace is away, which can take long.
    Queued,
}

struct Leaving<T> {
    cancel: Cancel,
    done: Done<Ended<T>>,
}

impl<T> Clone for Leaving<T> {
    fn clone(&self) -> Self {
        Self {
            cancel: self.cancel.clone(),
            done: self.done.clone(),
        }
    }
}

enum Turn<T: Clone> {
    Leaving {
        force: bool,
        leaving: Leaving<T>,
    },
    Returning {
        /// What it waits for. An undo can still cancel that.
        behind: Option<Leaving<T>>,
        is_undo: bool,
        /// The undo that does this one's work.
        instead: Arc<OnceLock<Done<Back>>>,
        done: Done<Back>,
    },
}

impl<T: Clone + Send + Sync + 'static> Turn<T> {
    async fn end(self) {
        match self {
            Self::Leaving { leaving, .. } => {
                leaving.done.await;
            }
            Self::Returning { done, .. } => {
                let _ = done.await;
            }
        }
    }
}

impl<T: Clone> Clone for Turn<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Leaving { force, leaving } => Self::Leaving {
                force: *force,
                leaving: leaving.clone(),
            },
            Self::Returning {
                behind,
                is_undo,
                instead,
                done,
            } => Self::Returning {
                behind: behind.clone(),
                is_undo: *is_undo,
                instead: Arc::clone(instead),
                done: done.clone(),
            },
        }
    }
}

type Turns<T> = HashMap<String, (u64, Turn<T>)>;

/// The last turn of each workspace that is not over yet.
pub struct Lanes<T: Clone> {
    turns: Arc<Mutex<Turns<T>>>,
    count: AtomicU64,
}

impl<T: Clone> Default for Lanes<T> {
    fn default() -> Self {
        Self {
            turns: Arc::default(),
            count: AtomicU64::default(),
        }
    }
}

const STOPPED: &str = "the daemon stopped working on the workspace";

impl<T: Clone + Send + Sync + 'static> Lanes<T> {
    /// Puts a workspace away after what goes on with it now. Whoever asks for the same meanwhile
    /// gets the same answer.
    pub fn leave<F>(
        &self,
        id: &str,
        force: bool,
        work: impl FnOnce(Cancel) -> F + Send + 'static,
    ) -> impl Future<Output = Ended<T>> + Send + 'static
    where
        F: Future<Output = Ended<T>> + Send + 'static,
    {
        let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
        let before = turns.get(id).map(|(_, turn)| turn.clone());
        match before {
            Some(Turn::Leaving {
                force: other,
                leaving,
            }) => match other == force {
                true => leaving.done,
                false => {
                    let error = "An archive with different force settings is already running.";
                    futures_util::future::ready(Ended::Failed(error.into()))
                        .boxed()
                        .shared()
                }
            },
            before => {
                let cancel = Cancel::default();
                let asked = cancel.clone();
                let work = async move {
                    if let Some(before) = before {
                        before.end().await;
                    }
                    work(asked).await
                };
                let (number, done, begin) = self.start(id, work, || Ended::Failed(STOPPED.into()));
                let leaving = Leaving {
                    cancel,
                    done: done.clone(),
                };
                turns.insert(id.into(), (number, Turn::Leaving { force, leaving }));
                drop(turns);
                begin.now();
                done
            }
        }
    }

    /// Brings a workspace back. An undo first cancels what puts it away now, and `work` hears
    /// since when its agents are away then.
    pub fn come_back<F>(
        &self,
        id: &str,
        is_undo: bool,
        work: impl FnOnce(Option<String>) -> F + Send + 'static,
    ) -> impl Future<Output = Back> + Send + 'static
    where
        F: Future<Output = Back> + Send + 'static,
    {
        let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
        let before = turns.get(id).map(|(_, turn)| turn.clone());
        let mut superseded = None;
        let behind = match before {
            None => None,
            Some(Turn::Leaving { leaving, .. }) => Some(leaving),
            Some(Turn::Returning {
                behind,
                is_undo: was_undo,
                instead,
                done,
            }) => {
                let waits = behind.filter(|leaving| leaving.done.peek().is_none());
                if !is_undo || was_undo || waits.is_none() {
                    return done;
                }
                superseded = Some(instead);
                waits
            }
        };
        if let Some(leaving) = behind.as_ref().filter(|_| is_undo) {
            leaving.cancel.0.store(true, Ordering::Relaxed);
        }
        let instead: Arc<OnceLock<Done<Back>>> = Arc::default();
        let (waits_for, other) = (behind.clone(), Arc::clone(&instead));
        let work = async move {
            let mut since = None;
            if let Some(leaving) = waits_for
                && let Ended::Canceled(at) = leaving.done.await
            {
                since = Some(at);
            }
            if let Some(other) = other.get() {
                return other.clone().await;
            }
            work(since).await
        };
        let (number, done, begin) = self.start(id, work, || Err(STOPPED.into()));
        if let Some(superseded) = superseded {
            let _ = superseded.set(done.clone());
        }
        let turn = Turn::Returning {
            behind,
            is_undo,
            instead,
            done: done.clone(),
        };
        turns.insert(id.into(), (number, turn));
        drop(turns);
        begin.now();
        done
    }

    /// Waits for what brings a workspace back now, unless that has to wait itself.
    pub async fn returned(&self, id: &str) -> Return {
        loop {
            let turn = {
                let turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
                turns.get(id).map(|(_, turn)| turn.clone())
            };
            let Some(Turn::Returning { behind, done, .. }) = turn else {
                return Return::Over;
            };
            if behind.is_some_and(|leaving| leaving.done.peek().is_none()) {
                return Return::Queued;
            }
            // Whoever asked for it hears how it went.
            let _ = done.await;
        }
    }

    /// Runs on its own, so that it also ends if whoever asked is gone. It waits for `Begin::now`, which comes when the
    /// turn is known.
    fn start<A: Clone + Send + Sync + 'static>(
        &self,
        id: &str,
        work: impl Future<Output = A> + Send + 'static,
        stopped: impl FnOnce() -> A + Send + 'static,
    ) -> (u64, Done<A>, Begin<A>) {
        let number = self.count.fetch_add(1, Ordering::Relaxed);
        let (turns, id) = (Arc::clone(&self.turns), id.to_owned());
        let (begin, begun) = oneshot::channel::<Work<A>>();
        let task = tokio::spawn(async move {
            let answer = match begun.await {
                Ok(work) => work.await,
                Err(_) => None,
            };
            let mut turns = turns.lock().unwrap_or_else(PoisonError::into_inner);
            if turns.get(&id).is_some_and(|(last, _)| *last == number) {
                turns.remove(&id);
            }
            answer
        });
        let done = async move { task.await.ok().flatten().unwrap_or_else(stopped) };
        let work = std::panic::AssertUnwindSafe(work).catch_unwind();
        let work = work.map(Result::ok).boxed();
        (number, done.boxed().shared(), Begin { work, begin })
    }
}

/// `None` if it panicked.
type Work<A> = BoxFuture<'static, Option<A>>;

/// Work that did not begin yet.
struct Begin<A> {
    work: Work<A>,
    begin: oneshot::Sender<Work<A>>,
}

impl<A: Send + 'static> Begin<A> {
    /// Does all up to the first point where it waits, so that the next request of the same client finds it begun.
    fn now(mut self) {
        let work = match (&mut self.work).now_or_never() {
            Some(answer) => std::future::ready(answer).boxed(),
            None => self.work,
        };
        // The other side waits for exactly this, unless the daemon ends.
        let _ = self.begin.send(work);
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::Notify;

    use super::*;

    /// Puts a workspace away once `go` says so, and looks then whether that is still wanted.
    fn slow(go: &Arc<Notify>) -> impl FnOnce(Cancel) -> BoxFuture<'static, Ended<u8>> + use<> {
        let go = Arc::clone(go);
        move |cancel| {
            async move {
                go.notified().await;
                match cancel.is_wanted() {
                    true => Ended::Canceled("then".into()),
                    false => Ended::Away(1),
                }
            }
            .boxed()
        }
    }

    #[tokio::test]
    async fn work_begins_before_the_next_request() {
        let lanes = Lanes::<u8>::default();
        let begun = Arc::new(AtomicU64::default());
        let count = || begun.load(Ordering::Relaxed);
        let (one, two) = (Arc::clone(&begun), Arc::clone(&begun));
        let away = lanes.leave("w", false, |_| async move {
            one.fetch_add(1, Ordering::Relaxed);
            tokio::task::yield_now().await;
            Ended::Away(1)
        });
        assert_eq!(count(), 1);
        let back = lanes.come_back("w", false, |_| async move {
            two.fetch_add(1, Ordering::Relaxed);
            Ok(())
        });
        // It waits for the one before.
        assert_eq!(count(), 1);
        assert_eq!(away.await, Ended::Away(1));
        back.await.unwrap();
        assert_eq!(count(), 2);
    }

    #[tokio::test]
    async fn an_undo_cancels_and_a_restore_waits() {
        let lanes = Lanes::default();
        let go = Arc::new(Notify::new());
        type Heard = Vec<(&'static str, Option<String>)>;
        let heard: Arc<Mutex<Heard>> = Arc::default();
        let back = |name| {
            let heard = Arc::clone(&heard);
            move |since| async move {
                heard.lock().unwrap().push((name, since));
                Ok(())
            }
        };
        let away = lanes.leave("w", false, slow(&go));
        let restored = lanes.come_back("w", false, back("restore"));
        go.notify_one();
        assert_eq!(away.await, Ended::Away(1));
        restored.await.unwrap();
        assert_eq!(*heard.lock().unwrap(), [("restore", None)]);

        // The undo also does what the restore before it was for.
        heard.lock().unwrap().clear();
        let away = lanes.leave("w", false, slow(&go));
        let restored = lanes.come_back("w", false, back("restore"));
        let undone = lanes.come_back("w", true, back("undo"));
        let again = lanes.come_back("w", true, back("again"));
        go.notify_one();
        assert_eq!(away.await, Ended::Canceled("then".into()));
        restored.await.unwrap();
        undone.await.unwrap();
        again.await.unwrap();
        assert_eq!(*heard.lock().unwrap(), [("undo", Some("then".into()))]);
        assert!(lanes.turns.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_return_is_waited_for_unless_it_waits_itself() {
        let lanes = Lanes::default();
        assert_eq!(lanes.returned("w").await, Return::Over);
        let go = Arc::new(Notify::new());
        let away = lanes.leave("w", false, slow(&go));
        assert_eq!(lanes.returned("w").await, Return::Over);
        let begin = Arc::new(Notify::new());
        let begun = Arc::clone(&begin);
        let undone = lanes.come_back("w", true, |_| async move {
            begun.notified().await;
            Ok(())
        });
        assert_eq!(lanes.returned("w").await, Return::Queued);
        go.notify_one();
        away.await;
        let mut returned = std::pin::pin!(lanes.returned("w"));
        assert_eq!((&mut returned).now_or_never(), None);
        begin.notify_one();
        assert_eq!(returned.await, Return::Over);
        undone.await.unwrap();
    }

    #[tokio::test]
    async fn the_same_wish_is_answered_once() {
        let lanes = Lanes::default();
        let go = Arc::new(Notify::new());
        let one = lanes.leave("w", false, slow(&go));
        let same = lanes.leave("w", false, |_| async { Ended::Away(2) });
        let forced = lanes.leave("w", true, |_| async { Ended::Away(3) });
        assert!(matches!(forced.await, Ended::Failed(_)));
        go.notify_one();
        assert_eq!((one.await, same.await), (Ended::Away(1), Ended::Away(1)));
        assert_eq!(
            lanes.leave("w", true, |_| async { Ended::Away(4) }).await,
            Ended::Away(4)
        );
    }
}
