//! Whether the daemon is still there.
//!
//! A connection can die without a word, above all while a phone sleeps. So the client sends a ping
//! now and then. Anything that comes in proves that the connection lives, because a long download
//! can hold up the answer. One ping is out at a time, and whoever wants another one shares it.

use std::time::Duration;

use crate::connection::Due;
use crate::time::{Moment, Timers};

/// From the end of one check to the next.
const PAUSE: Duration = Duration::from_secs(10);
const PATIENCE: Duration = Duration::from_secs(15);
/// The user is looking, so this is shorter.
const PATIENCE_IN_FRONT: Duration = Duration::from_secs(5);
/// A timer that is later than this went through a sleep of the system, so its silence means nothing.
const SLACK: Duration = Duration::from_secs(2);
const MOST_MISSES: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Timer {
    /// The next check.
    Check,
    /// Nothing came since the ping.
    Silence,
    Measurement(MeasurementId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MeasurementId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Check {
    /// Goes on all the time.
    Regular,
    /// The user came back to the app.
    InFront,
}

impl Check {
    fn patience(self) -> Duration {
        match self {
            Self::Regular => PATIENCE,
            Self::InFront => PATIENCE_IN_FRONT,
        }
    }
}

#[derive(Debug)]
struct Ping {
    sent: Moment,
    patience: Duration,
    /// `None` if it was only sent to measure, which never ends a connection.
    check: Option<Check>,
    /// The checks that wait for how it ends. They may have joined a ping of somebody else.
    waiting: Vec<Check>,
    heard: bool,
}

#[derive(Debug)]
struct Measurement {
    id: MeasurementId,
    since: Duration,
    patience: Duration,
}

/// What to do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub(crate) enum Next {
    Nothing,
    SendPing,
    GiveUp {
        patience: Duration,
        /// The user already waited, so do not wait to connect again.
        at_once: bool,
    },
}

#[derive(Debug)]
pub(crate) struct Liveness {
    regular: bool,
    ping: Option<Ping>,
    misses: u8,
    measurements: Vec<Measurement>,
    next_measurement: u64,
    round_trip: Option<Duration>,
}

impl Liveness {
    /// Unless `regular`, it only checks when somebody asks.
    pub fn new(regular: bool) -> Self {
        Self {
            regular,
            ping: None,
            misses: 0,
            measurements: vec![],
            next_measurement: 0,
            round_trip: None,
        }
    }

    /// How long the last check took to be answered.
    pub fn round_trip(&self) -> Option<Duration> {
        self.round_trip
    }

    pub fn connected(&mut self, now: Moment, timers: &mut Timers<Due>) {
        self.round_trip = None;
        timers.cancel(&Timer::Check.into());
        self.plan(now, timers);
    }

    /// Forgets the ping. The measurements that wait have failed.
    pub fn disconnected(&mut self, timers: &mut Timers<Due>) -> Vec<MeasurementId> {
        self.ping = None;
        timers.cancel(&Timer::Check.into());
        timers.cancel(&Timer::Silence.into());
        let failed: Vec<_> = self.measurements.drain(..).map(|one| one.id).collect();
        for id in &failed {
            timers.cancel(&Timer::Measurement(*id).into());
        }
        failed
    }

    /// Anything came in, even a part of a message.
    pub fn heard(&mut self) {
        self.misses = 0;
        if let Some(ping) = &mut self.ping {
            ping.heard = true;
        }
    }

    /// An answer to a ping came. Returns the measurements that it ends.
    pub fn answered(
        &mut self,
        now: Moment,
        timers: &mut Timers<Due>,
    ) -> Vec<(MeasurementId, Duration)> {
        let measured: Vec<_> = self
            .measurements
            .drain(..)
            .map(|one| (one.id, now.steady.saturating_sub(one.since)))
            .collect();
        for (id, _) in &measured {
            timers.cancel(&Timer::Measurement(*id).into());
        }
        if let Some(ping) = self.ping.take() {
            timers.cancel(&Timer::Silence.into());
            if !ping.waiting.is_empty() {
                self.round_trip = Some(now.steady.saturating_sub(ping.sent.steady));
                self.plan(now, timers);
            }
        }
        measured
    }

    /// Measures until the next answer to a ping, whichever ping it is for.
    pub fn measure(
        &mut self,
        now: Moment,
        timers: &mut Timers<Due>,
        patience: Duration,
    ) -> (MeasurementId, Next) {
        let id = MeasurementId(self.next_measurement);
        self.next_measurement += 1;
        timers.set(now, patience, Timer::Measurement(id).into());
        let next = self.ping(now, timers, patience, None);
        // The time counts from the ping, also for one that was already out.
        let since = self.ping.as_ref().map_or(now, |ping| ping.sent).steady;
        self.measurements.push(Measurement {
            id,
            since,
            patience,
        });
        (id, next)
    }

    /// Ends a measurement that took too long. Returns how long it was allowed to take.
    pub fn too_slow(&mut self, id: MeasurementId) -> Option<Duration> {
        let place = self.measurements.iter().position(|one| one.id == id)?;
        Some(self.measurements.remove(place).patience)
    }

    /// The regular check is due.
    pub fn check(&mut self, now: Moment, timers: &mut Timers<Due>) -> Next {
        self.start(now, timers, Check::Regular)
    }

    /// The user came back. What was missed before does not count, and a ping that was out while
    /// the system slept says more about the sleep than about the connection.
    pub fn came_to_front(&mut self, now: Moment, timers: &mut Timers<Due>) -> Next {
        match &mut self.ping {
            Some(ping) if ping.check == Some(Check::InFront) => return Next::Nothing,
            Some(ping) if ping.check == Some(Check::Regular) => self.ping = None,
            Some(ping) => ping.heard = false,
            None => {}
        }
        self.misses = 0;
        self.start(now, timers, Check::InFront)
    }

    /// The time for an answer is over.
    pub fn silence(&mut self, now: Moment, timers: &mut Timers<Due>) -> Next {
        let Some(ping) = self.ping.take() else {
            return Next::Nothing;
        };
        let took = now.wall.saturating_sub(ping.sent.wall);
        let slept = ping.check == Some(Check::InFront) && took > ping.patience + SLACK;
        if slept {
            self.misses = 0;
        } else if let Some(check) = ping.check.filter(|_| !ping.heard) {
            self.misses += 1;
            if self.misses >= MOST_MISSES {
                self.misses = 0;
                return Next::GiveUp {
                    patience: ping.patience,
                    at_once: check == Check::InFront,
                };
            }
        }
        let alive = ping.heard && !slept;
        if !alive && ping.waiting.contains(&Check::InFront) {
            return self.start(now, timers, Check::InFront);
        }
        if !ping.waiting.is_empty() {
            self.plan(now, timers);
        }
        Next::Nothing
    }

    fn plan(&self, now: Moment, timers: &mut Timers<Due>) {
        if self.regular {
            timers.set(now, PAUSE, Timer::Check.into());
        }
    }

    fn start(&mut self, now: Moment, timers: &mut Timers<Due>, check: Check) -> Next {
        timers.cancel(&Timer::Check.into());
        let next = self.ping(now, timers, check.patience(), Some(check));
        if let Some(ping) = &mut self.ping {
            ping.waiting.push(check);
        }
        next
    }

    fn ping(
        &mut self,
        now: Moment,
        timers: &mut Timers<Due>,
        patience: Duration,
        check: Option<Check>,
    ) -> Next {
        if self.ping.is_some() {
            return Next::Nothing;
        }
        timers.set(now, patience, Timer::Silence.into());
        self.ping = Some(Ping {
            sent: now,
            patience,
            check,
            waiting: vec![],
            heard: false,
        });
        Next::SendPing
    }
}
