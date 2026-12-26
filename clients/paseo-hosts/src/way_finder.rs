//! Decides which way to a host the app takes: the first that works, then the fastest.
//!
//! It only decides. Whoever uses it tries the ways and tells how that went.

use std::time::Duration;

use crate::{Connection, Host};

/// How long a way in use is trusted before it is looked at again.
const STEADY: Duration = Duration::from_secs(10);
/// How often to try other ways while none works, once that has been so for a while.
const PATIENT: Duration = Duration::from_secs(30);
/// How often to try other ways while one works. It doubles while none of them is better.
const ASIDE: Duration = Duration::from_mins(2);
const LONGEST_ASIDE: Duration = Duration::from_mins(30);
/// The way in use is as fast as it was at best in this time, since it can be busy.
const WINDOW: Duration = Duration::from_mins(1);
/// Another way has to be faster by this and by this part of the time.
const LEAST_GAIN: f64 = 40.;
const LEAST_PART: f64 = 0.35;
/// And that as often in a row.
const WINS: u32 = 3;

/// How often to call [`WayFinder::look`].
pub const LOOK_AGAIN: Duration = Duration::from_secs(2);

/// What is known of a way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    Pending,
    Unavailable,
    /// How long the daemon takes to answer there.
    Available(Duration),
}

/// Why a way can't be taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failed {
    Unreachable,
    /// The daemon doesn't take the app in, and won't before something changes.
    Refused,
}

/// How it is with the way in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InUse {
    pub is_connected: bool,
    pub round_trip: Option<Duration>,
}

/// To take another way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub to: Connection,
    /// The way in use still works. It is only left once the other one is open.
    pub is_better: bool,
    is_upgrade: bool,
}

#[derive(Debug)]
struct Way {
    connection: Connection,
    first_seen: Duration,
    tried: Option<Duration>,
    probe: Option<Probe>,
    is_refused: bool,
}

/// Some ways that are tried together.
#[derive(Debug, Default)]
struct Round {
    waiting: Vec<Connection>,
    tried: Vec<Connection>,
}

#[derive(Debug, Default)]
pub struct WayFinder {
    ways: Vec<Way>,
    preferred: Option<Connection>,
    active: Option<Connection>,
    /// The active one, also after it failed.
    latest: Option<Connection>,
    round: Option<Round>,
    /// How often nothing better was found.
    in_vain: u32,
    winning: Option<(Connection, u32)>,
    round_trips: Vec<(Duration, Duration)>,
}

impl WayFinder {
    /// The ways to `host` have changed, or are new. Call [`Self::look`] next.
    pub fn follow(&mut self, now: Duration, host: &Host) {
        let preferred = host.chosen().map(Connection::way);
        let is_same = self.ways.iter().map(|way| way.connection.clone());
        let is_same = is_same.eq(host.connections().iter().map(Connection::way));
        let is_preferred_new = self.preferred != preferred && self.latest != preferred;
        if !is_same || is_preferred_new {
            self.round = None;
            self.winning = None;
            self.in_vain = 0;
            for way in &mut self.ways {
                way.is_refused = false;
                way.tried = None;
            }
        }
        let mut before = std::mem::take(&mut self.ways);
        let ways = host.connections().iter().map(|connection| {
            let connection = connection.way();
            let known = before.iter().position(|way| way.connection == connection);
            known.map_or_else(
                || Way {
                    connection,
                    first_seen: now,
                    tried: None,
                    probe: None,
                    is_refused: false,
                },
                |known| before.swap_remove(known),
            )
        });
        self.ways = ways.collect();
        self.preferred = preferred;
        if self
            .latest
            .as_ref()
            .is_some_and(|latest| self.way(latest).is_none())
        {
            self.latest = None;
        }
        if self
            .active
            .as_ref()
            .is_some_and(|active| self.way(active).is_none())
        {
            self.active = None;
        }
    }

    /// The way in use, if one is.
    pub fn active(&self) -> Option<&Connection> {
        self.active.as_ref()
    }

    pub fn is_going(&self, way: &Connection) -> bool {
        self.active == Some(way.way())
    }

    pub fn probe(&self, connection: &Connection) -> Option<Probe> {
        self.way(&connection.way())?.probe
    }

    /// Which ways to try now, all at once. The way in use is not among them.
    pub fn look(&mut self, now: Duration, in_use: InUse) -> (Vec<Connection>, Option<Move>) {
        if self.round.is_some() {
            return (vec![], None);
        }
        let is_online = in_use.is_connected && self.active.is_some();
        let aside = (ASIDE * 2_u32.saturating_pow(self.in_vain)).min(LONGEST_ASIDE);
        let active = self.active.clone();
        let is_active = |way: &Way| active.as_ref() == Some(&way.connection);
        let is_due = |way: &&mut Way| {
            let every = if is_online && is_active(way) {
                STEADY
            } else if is_online {
                aside
            } else {
                match now.saturating_sub(way.first_seen).as_secs() {
                    ..10 => Duration::from_secs(2),
                    10..30 => Duration::from_secs(5),
                    30..60 => STEADY,
                    60.. => PATIENT,
                }
            };
            !way.is_refused
                && way
                    .tried
                    .is_none_or(|tried| now.saturating_sub(tried) >= every)
        };
        let mut due = vec![];
        for way in self.ways.iter_mut().filter(is_due) {
            way.tried = Some(now);
            let is_known = matches!(way.probe, Some(Probe::Available(_)));
            if !(is_online && is_active(way) && is_known) {
                way.probe = Some(Probe::Pending);
            }
            due.push(way.connection.clone());
        }
        if due.is_empty() {
            return (vec![], None);
        }
        due.sort_by_key(|way| (!way.is_socket(), self.preferred.as_ref() != Some(way)));
        let has_active = active.is_some_and(|active| {
            let is_there = due.contains(&active);
            due.retain(|way| *way != active);
            is_there
        });
        self.round = Some(Round {
            waiting: due.clone(),
            tried: due.clone(),
        });
        if has_active {
            self.look_at_active(now, in_use);
        }
        let then = self.finish(now, in_use);
        (due, then)
    }

    fn look_at_active(&mut self, now: Duration, in_use: InUse) {
        let probe = match in_use {
            InUse {
                is_connected: false,
                ..
            } => Probe::Unavailable,
            InUse {
                round_trip: Some(took),
                ..
            } => {
                self.sample(now, took);
                Probe::Available(took)
            }
            InUse {
                round_trip: None, ..
            } => return,
        };
        self.set_active_probe(probe);
    }

    /// A way is open. It is taken at once if there is none so far.
    pub fn opened(&mut self, way: &Connection) -> Option<Move> {
        let way = way.way();
        let is_wanted = self.is_waited_for(&way) && self.active.is_none();
        is_wanted.then(|| {
            self.take(way.clone());
            Move {
                to: way,
                is_better: false,
                is_upgrade: false,
            }
        })
    }

    /// The app is connected this way, without having been told to go it.
    pub fn connected(&mut self, way: &Connection) {
        if self.active.is_none() && self.way(&way.way()).is_some() {
            self.take(way.way());
        }
    }

    /// What came of a way that [`Self::look`] named.
    pub fn heard(
        &mut self,
        now: Duration,
        way: &Connection,
        took: Result<Duration, Failed>,
        in_use: InUse,
    ) -> Option<Move> {
        let way = way.way();
        if !self.is_waited_for(&way) {
            return None;
        }
        if let Some(known) = self.way_mut(&way) {
            known.probe = Some(took.map_or(Probe::Unavailable, Probe::Available));
            known.is_refused |= took == Err(Failed::Refused);
        }
        let round = self.round.as_mut()?;
        round.waiting.retain(|waiting| *waiting != way);
        self.finish(now, in_use)
    }

    /// All ways of a round have answered.
    fn finish(&mut self, now: Duration, in_use: InUse) -> Option<Move> {
        let round = self.round.take_if(|round| round.waiting.is_empty())?;
        let found = self.decide(now, in_use, &round.tried);
        if found.is_some() {
            // Until it is clear how that went, nothing else is tried.
            self.round = Some(Round::default());
        }
        if let Some(found) = found.as_ref().filter(|found| !found.is_better) {
            self.take(found.to.clone());
        }
        found
    }

    fn decide(&mut self, now: Duration, in_use: InUse, tried: &[Connection]) -> Option<Move> {
        let because = |to, is_better, is_upgrade| Move {
            to,
            is_better,
            is_upgrade,
        };
        let Some(active) = self.active.clone() else {
            return self.best(|_| true).map(|to| because(to, false, false));
        };
        let known = self.way(&active)?;
        // It may have come back since it was looked at.
        if known.probe == Some(Probe::Unavailable) && !known.is_refused && in_use.is_connected {
            let probe = in_use.round_trip.map_or(Probe::Pending, Probe::Available);
            self.set_active_probe(probe);
        }
        let known = self.way(&active)?;
        let mut tried = tried.to_vec();
        tried.retain(|way| *way != active);
        if known.probe == Some(Probe::Unavailable) || known.is_refused {
            self.winning = None;
            let best = self.best(|_| true).filter(|best| *best != active);
            return best.map(|to| because(to, false, false));
        }
        if tried.is_empty() {
            return None;
        }
        if let Some(to) = self.upgrade(&active, &tried) {
            self.winning = None;
            return Some(because(to, true, true));
        }
        let fastest = tried.iter().filter_map(|way| Some((way, self.took(way)?)));
        let fastest = fastest.min_by_key(|(_, took)| *took);
        let Some((fastest, took)) = fastest.filter(|_| !active.is_socket()) else {
            self.search_less();
            return None;
        };
        let best = self.baseline(now, in_use)?;
        let milliseconds = |time: Duration| time.as_secs_f64() * 1000.;
        let gain = milliseconds(best) - milliseconds(took);
        if gain < LEAST_GAIN.max(milliseconds(best) * LEAST_PART) {
            self.search_less();
            return None;
        }
        self.in_vain = 0;
        let wins = match self.winning.take() {
            Some((way, wins)) if way == *fastest => wins + 1,
            _ => 1,
        };
        if wins >= WINS {
            return Some(because(fastest.clone(), true, false));
        }
        self.winning = Some((fastest.clone(), wins));
        None
    }

    /// How a [`Move`] went.
    pub fn moved(&mut self, went: &Move, how: Result<(), Failed>) {
        // Those that are still tried can go on.
        self.round.take_if(|round| round.waiting.is_empty());
        match how {
            Ok(()) => self.take(went.to.clone()),
            Err(why) => {
                if why == Failed::Refused {
                    self.refuse(&went.to);
                }
                if !went.is_better {
                    self.active = None;
                    self.try_others(why);
                } else if went.is_upgrade {
                    self.search_less();
                }
            }
        }
    }

    /// The way in use is not connected any more. It may come back by itself.
    pub fn lost(&mut self) {
        self.winning = None;
        self.round_trips.clear();
        self.in_vain = 0;
    }

    /// The daemon doesn't take the app in on the way in use. Call [`Self::look`] next.
    pub fn refused(&mut self) {
        self.lost();
        if let Some(active) = self.active.take() {
            self.refuse(&active);
            self.try_others(Failed::Refused);
        }
    }

    fn refuse(&mut self, way: &Connection) {
        if let Some(way) = self.way_mut(way) {
            way.is_refused = true;
            way.probe = Some(Probe::Unavailable);
        }
    }

    /// A daemon that refuses is there, so another way may work at once.
    fn try_others(&mut self, why: Failed) {
        if why != Failed::Refused {
            return;
        }
        for way in self.ways.iter_mut().filter(|way| !way.is_refused) {
            way.tried = None;
        }
    }

    fn take(&mut self, way: Connection) {
        self.latest = Some(way.clone());
        self.active = Some(way);
        self.round_trips.clear();
        self.in_vain = 0;
    }

    fn way(&self, connection: &Connection) -> Option<&Way> {
        self.ways.iter().find(|way| way.connection == *connection)
    }

    fn way_mut(&mut self, connection: &Connection) -> Option<&mut Way> {
        self.ways
            .iter_mut()
            .find(|way| way.connection == *connection)
    }

    fn set_active_probe(&mut self, probe: Probe) {
        let active = self.active.clone();
        if let Some(way) = active.and_then(|active| self.way_mut(&active)) {
            way.probe = Some(probe);
        }
    }

    fn is_waited_for(&self, way: &Connection) -> bool {
        let round = self.round.as_ref();
        round.is_some_and(|round| round.waiting.contains(way))
    }

    fn took(&self, way: &Connection) -> Option<Duration> {
        match self.way(way)?.probe? {
            Probe::Available(took) => Some(took),
            Probe::Pending | Probe::Unavailable => None,
        }
    }

    fn is_preferred(&self, way: &Connection) -> bool {
        self.preferred.as_ref() == Some(way)
    }

    /// A socket is better than any network. Among sockets the preferred one is the best, then the
    /// fastest, and the other way round among the others.
    fn best(&self, may_be: impl Fn(&Connection) -> bool) -> Option<Connection> {
        let ways = self.ways.iter().map(|way| &way.connection);
        let ways = ways.filter(|way| may_be(way));
        let ways = ways.filter_map(|way| Some((way, self.took(way)?)));
        let best = ways.min_by_key(|(way, took)| {
            let is_other = !self.is_preferred(way);
            (
                !way.is_socket(),
                way.is_socket() && is_other,
                *took,
                is_other,
            )
        });
        best.map(|(way, _)| way.clone())
    }

    /// A socket is taken at once in place of a network, and so is the preferred one.
    fn upgrade(&self, active: &Connection, tried: &[Connection]) -> Option<Connection> {
        let is_better = |way: &Connection| way.is_socket() && tried.contains(way);
        if !active.is_socket() {
            return self.best(is_better);
        }
        self.best(|way| is_better(way) && self.is_preferred(way) && way != active)
    }

    fn search_less(&mut self) {
        self.winning = None;
        if ASIDE * 2_u32.saturating_pow(self.in_vain) < LONGEST_ASIDE {
            self.in_vain += 1;
        }
    }

    fn sample(&mut self, now: Duration, took: Duration) {
        let is_recent = |(at, _): &(Duration, _)| now.saturating_sub(*at) <= WINDOW;
        self.round_trips.retain(is_recent);
        self.round_trips.push((now, took));
    }

    fn baseline(&mut self, now: Duration, in_use: InUse) -> Option<Duration> {
        let took = in_use.round_trip.filter(|_| in_use.is_connected)?;
        self.sample(now, took);
        self.round_trips.iter().map(|(_, took)| *took).min()
    }
}
