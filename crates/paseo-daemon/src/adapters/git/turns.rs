//! Lets only so many Git commands run at the same time.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use paseo_core::git::{Limits, Turn, Turns, Urgency};
use tokio::runtime::Handle;
use tokio::sync::oneshot::{self, Sender};
use tokio::time::{sleep_until, timeout};

/// The limits are for the whole program, so there is one of this.
static ALL: LazyLock<Gate> = LazyLock::new(|| Gate::new(Limits::default()));

tokio::task_local! {
    static URGENCY: Urgency;
}

/// One that waits looks by itself after this time, in case that nobody calls it.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// How many commands there may be from now on.
pub fn limit(limits: Limits) {
    ALL.lock().limits = limits;
}

/// Says how urgent the Git commands in `work` are. That does not count for the tasks that it spawns.
pub fn with_urgency<F: Future>(urgency: Urgency, work: F) -> impl Future<Output = F::Output> {
    URGENCY.scope(urgency, work)
}

/// Waits until a command may start. It may run as long as the turn is kept.
pub(super) async fn turn() -> Option<Room> {
    let urgency = URGENCY.try_with(|urgency| *urgency);
    ALL.turn(urgency.unwrap_or(Urgency::Normal)).await
}

#[derive(Debug)]
struct Gate {
    turns: Mutex<Turns<Sender<Room>>>,
    /// Somebody calls the next one as soon as it may start.
    is_timed: AtomicBool,
}

/// Room for one command.
#[derive(Debug)]
pub(super) struct Room(&'static Gate);

impl Drop for Room {
    fn drop(&mut self) {
        self.0.lock().ended();
        self.0.call();
    }
}

/// The task that calls the next one can end early, together with everything else.
struct Timed(&'static Gate);

impl Drop for Timed {
    fn drop(&mut self) {
        self.0.is_timed.store(false, Ordering::Relaxed);
    }
}

impl Gate {
    fn new(limits: Limits) -> Self {
        Self {
            turns: Mutex::new(Turns::new(limits)),
            is_timed: AtomicBool::new(false),
        }
    }

    /// `None` never comes, because nobody forgets one that waits.
    async fn turn(&'static self, urgency: Urgency) -> Option<Room> {
        let (sender, mut called) = oneshot::channel();
        self.lock().wait(urgency, sender);
        loop {
            self.call();
            if let Ok(room) = timeout(LOOK_AGAIN, &mut called).await {
                return room.ok();
            }
        }
    }

    /// Gives a turn to everybody who can have one.
    fn call(&'static self) {
        loop {
            let next = self.lock().next(Instant::now(), Sender::is_closed);
            match next {
                // If that one is gone by now, its room goes to the next one.
                Turn::Of(one) => drop(one.send(Room(self))),
                Turn::Later(at) => return self.call_at(at),
                Turn::Nobody => return,
            }
        }
    }

    fn call_at(&'static self, at: Instant) {
        let Ok(runtime) = Handle::try_current() else {
            return;
        };
        if !self.is_timed.swap(true, Ordering::Relaxed) {
            let timed = Timed(self);
            runtime.spawn(async move {
                sleep_until(at.into()).await;
                drop(timed);
                self.call();
            });
        }
    }

    fn lock(&self) -> MutexGuard<'_, Turns<Sender<Room>>> {
        // Every change is a single step, so the list is whole after a panic.
        self.turns.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use super::*;

    fn gate(at_once: usize, per_second: usize) -> &'static Gate {
        let [at_once, per_second] = [at_once, per_second].map(|it| NonZeroUsize::new(it).unwrap());
        Box::leak(Box::new(Gate::new(Limits {
            at_once,
            per_second,
        })))
    }

    const SOON: Duration = Duration::from_millis(50);

    #[tokio::test]
    async fn one_that_gives_up_does_not_keep_the_others_waiting() {
        let gate = gate(1, 1000);
        let first = gate.turn(Urgency::Normal).await;
        let gives_up = timeout(SOON, gate.turn(Urgency::High)).await;
        assert!(gives_up.is_err());
        let mut waits = std::pin::pin!(gate.turn(Urgency::Normal));
        assert!(timeout(SOON, &mut waits).await.is_err());
        drop(first);
        assert!(timeout(SOON, waits).await.unwrap().is_some());
        // Also one that gives up after it was called.
        let first = gate.turn(Urgency::Normal).await;
        {
            let mut called = std::pin::pin!(gate.turn(Urgency::Normal));
            assert!(futures_util::poll!(&mut called).is_pending());
            drop(first);
        }
        let next = timeout(SOON, gate.turn(Urgency::Normal)).await;
        assert!(next.unwrap().is_some());
    }

    #[tokio::test]
    async fn a_request_goes_before_a_fetch_that_has_not_started() {
        let gate = gate(8, 1);
        drop(gate.turn(Urgency::Normal).await);
        let (done, mut order) = tokio::sync::mpsc::unbounded_channel();
        for urgency in [Urgency::Background, Urgency::Background, Urgency::Normal] {
            let done = done.clone();
            tokio::spawn(async move {
                let _turn = gate.turn(urgency).await;
                done.send(urgency).unwrap();
            });
            tokio::time::sleep(SOON).await;
        }
        let began = Instant::now();
        assert_eq!(order.recv().await, Some(Urgency::Normal));
        assert_eq!(order.recv().await, Some(Urgency::Background));
        assert!(began.elapsed() > Duration::from_millis(1500));
    }

    #[tokio::test]
    async fn the_commands_of_some_work_are_as_urgent_as_that() {
        let now = || URGENCY.try_with(|urgency| *urgency).ok();
        let within = with_urgency(Urgency::High, async { now() }).await;
        assert_eq!((within, now()), (Some(Urgency::High), None));
    }
}
