//! Looks for a text in a whole chat, and goes from one match to the next.
//!
//! The daemon tells which messages have the text. How often, and where, only shows once a message is drawn. So the
//! counts are the daemon's guesses for all messages that nobody went to yet.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use paseo_client::chat::{Content, Place, Row};
use paseo_client::chats::OpenChat;
use paseo_client::time::Moment;
use paseo_protocol::{
    AgentTimelineSearchResponseMessagePayload,
    AgentTimelineSearchResponseMessagePayloadLocationsItemRole as Written,
};

/// Somebody who writes this fast is not done yet.
const PAUSE: Duration = Duration::from_millis(120);
/// A message that was loaded has so long to get into the chat.
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

/// A message that has the text, as the daemon sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub seq: i64,
    pub role: Role,
    pub count: usize,
}

/// Some of the messages that have the text, from the oldest to the newest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub epoch: Arc<str>,
    pub hits: Vec<Hit>,
    /// Where the next page starts, if there is one.
    pub next: Option<i64>,
}

impl From<AgentTimelineSearchResponseMessagePayload> for Page {
    fn from(found: AgentTimelineSearchResponseMessagePayload) -> Self {
        let hits = found.locations.into_iter().map(|location| Hit {
            seq: location.seq,
            role: match location.role {
                Written::User => Role::User,
                Written::Assistant => Role::Assistant,
            },
            // Daemons before 0.9.0 do not count.
            count: location
                .count
                .map_or(1, |count| count.try_into().unwrap_or_default()),
        });
        Self {
            epoch: found.epoch.into(),
            hits: hits.collect(),
            next: found.next_cursor,
        }
    }
}

/// Which match of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    At(usize),
    Last,
}

/// What a message turned out to have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revealed {
    /// The match that is shown now, counted from 0.
    pub at: usize,
    pub count: usize,
}

/// What an answer belongs to. Answers to what nobody wants to know any more are left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run(u64);

/// What somebody else has to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task {
    /// Ask the daemon, and tell the answer with [`Find::answered`].
    Search {
        run: Run,
        query: String,
        cursor: Option<i64>,
    },
    /// Get the messages around this place, and tell with [`Find::loaded`] when that is over.
    Load { run: Run, place: Place },
    /// Go to a match in a message and mark it. Tell with [`Find::revealed`] what is there.
    Reveal { run: Run, id: String, which: Which },
    /// No match is marked any more, and nobody goes to one.
    Forget,
}

/// Why a search ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The daemon did not answer.
    Connection,
    /// The chat has other messages now than those that were searched.
    HistoryChanged,
    /// A match is there, but could not be shown.
    Reveal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    /// There is nothing to look for.
    #[default]
    Idle,
    Searching,
    Loading,
    Ready {
        /// The shown match among all in the chat, counted from 0.
        at: usize,
        count: usize,
    },
    Failed(Failure),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Forward,
    Back,
}

/// What it waits for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Wait {
    #[default]
    Nothing,
    /// The user writes. On the steady clock.
    Typing {
        until: Duration,
    },
    Page,
    Load(Walk),
    /// The message was loaded, but is not in the chat yet.
    Row(Walk, Duration),
    Reveal(Walk),
    /// Another match in the same message.
    RevealNear(Way),
}

/// Goes from message to message until one shows a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Walk {
    at: usize,
    way: Way,
    /// How many messages it looks at before it gives up.
    left: usize,
}

#[derive(Debug, Clone)]
struct Location {
    hit: Hit,
    target: Option<Target>,
}

/// The message of a chat that a hit is in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    id: String,
    seq: i64,
    /// The last number before it.
    before: i64,
}

#[derive(Debug, Default)]
pub struct Find {
    is_open: bool,
    query: String,
    phase: Phase,
    /// The message that is shown because of the search.
    selected: Option<String>,
    history: Arc<OpenChat>,
    /// The epoch of what was found.
    epoch: Option<Arc<str>>,
    /// The latest rewind when the search started. Another one took messages away.
    rewound: Option<Option<i64>>,
    locations: Vec<Location>,
    /// Which of them is shown, and what it has.
    current: usize,
    shown: Option<Revealed>,
    wait: Wait,
    run: u64,
    tasks: VecDeque<Task>,
}

impl Find {
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The message that has the match. It has to show everything that it says.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn next_task(&mut self) -> Option<Task> {
        self.tasks.pop_front()
    }

    /// Looks again for what was looked for last.
    pub fn open(&mut self, history: Arc<OpenChat>, now: Moment) {
        if self.is_open {
            return;
        }
        self.is_open = true;
        self.history = history;
        self.retry(now);
    }

    pub fn close(&mut self) {
        self.cancel();
        self.is_open = false;
        self.phase = Phase::Idle;
        self.selected = None;
        self.history = Arc::default();
    }

    pub fn set_query(&mut self, query: &str, now: Moment) {
        query.clone_into(&mut self.query);
        self.retry(now);
    }

    pub fn retry(&mut self, now: Moment) {
        self.cancel();
        self.locations.clear();
        self.epoch = None;
        self.rewound = None;
        self.shown = None;
        self.selected = None;
        if self.query.trim().is_empty() {
            self.phase = Phase::Idle;
            return;
        }
        self.phase = Phase::Searching;
        self.wait = Wait::Typing {
            until: now.steady + PAUSE,
        };
    }

    /// The chat has something new.
    pub fn show(&mut self, history: Arc<OpenChat>) {
        if !self.is_open {
            return;
        }
        self.history = history;
        let epoch = self.history_epoch();
        let is_other = self.epoch.is_some() && epoch.is_some() && epoch != self.epoch.as_ref();
        let is_rewound = self
            .rewound
            .is_some_and(|rewound| rewound != self.history.rewound);
        if is_other || is_rewound {
            self.fail(Failure::HistoryChanged);
        }
        if let Wait::Row(walk, _) = self.wait {
            self.look_for_row(walk);
        }
    }

    /// When to call [`Find::tick`], on the steady clock.
    pub fn wake_at(&self) -> Option<Duration> {
        match self.wait {
            Wait::Typing { until } | Wait::Row(_, until) => Some(until),
            _ => None,
        }
    }

    pub fn tick(&mut self, now: Moment) {
        if self.wake_at().is_none_or(|at| now.steady < at) {
            return;
        }
        match self.wait {
            Wait::Typing { .. } => {
                self.rewound = Some(self.history.rewound);
                self.ask(None);
            }
            _ => self.fail(Failure::Reveal),
        }
    }

    /// `None` if the daemon did not answer.
    pub fn answered(&mut self, run: Run, page: Option<Page>) {
        if run != Run(self.run) || self.wait != Wait::Page {
            return;
        }
        let Some(page) = page else {
            return self.fail(Failure::Connection);
        };
        let known = [self.history_epoch(), self.epoch.as_ref()];
        if known.into_iter().flatten().any(|own| *own != page.epoch) {
            return self.fail(Failure::HistoryChanged);
        }
        self.epoch = Some(page.epoch);
        let new = page.hits.into_iter();
        self.locations
            .extend(new.map(|hit| Location { hit, target: None }));
        match page.next {
            Some(cursor) => self.ask(Some(cursor)),
            None => self.start(0, Way::Forward),
        }
    }

    pub fn loaded(&mut self, run: Run, is_ok: bool, now: Moment) {
        let Wait::Load(walk) = self.wait else { return };
        if run != Run(self.run) {
            return;
        }
        if !is_ok {
            return self.fail(Failure::Connection);
        }
        self.wait = Wait::Row(walk, now.steady + PATIENCE);
        self.look_for_row(walk);
    }

    /// `None` if the message could not be shown.
    pub fn revealed(&mut self, run: Run, revealed: Option<Revealed>) {
        if run != Run(self.run) {
            return;
        }
        let Some(revealed) = revealed else {
            return self.fail(Failure::Reveal);
        };
        match self.wait {
            Wait::RevealNear(_) if revealed.count > 0 => self.settle(revealed),
            Wait::RevealNear(way) => self.start_beside(way),
            Wait::Reveal(walk) if revealed.count > 0 => {
                self.current = walk.at;
                self.settle(revealed);
            }
            Wait::Reveal(mut walk) => {
                self.locations.remove(walk.at);
                if walk.way == Way::Back {
                    walk.at = walk.at.checked_sub(1).unwrap_or(usize::MAX);
                }
                self.go(walk);
            }
            _ => {}
        }
    }

    pub fn next(&mut self) {
        self.step(Way::Forward);
    }

    pub fn previous(&mut self) {
        self.step(Way::Back);
    }

    fn step(&mut self, way: Way) {
        let (Phase::Ready { count: 1.., .. }, Some(shown)) = (self.phase, self.shown) else {
            return;
        };
        self.cancel();
        let at = match way {
            Way::Forward => Some(shown.at + 1).filter(|at| *at < shown.count),
            Way::Back => shown.at.checked_sub(1),
        };
        match (at, &self.selected) {
            (Some(at), Some(id)) => {
                let id = id.clone();
                self.reveal(id, Which::At(at), Wait::RevealNear(way));
            }
            _ => self.start_beside(way),
        }
    }

    fn cancel(&mut self) {
        self.run += 1;
        self.wait = Wait::Nothing;
        self.tasks.clear();
        self.tasks.push_back(Task::Forget);
    }

    fn fail(&mut self, failure: Failure) {
        if self.phase == Phase::Failed(failure) {
            return;
        }
        self.cancel();
        self.phase = Phase::Failed(failure);
        self.selected = None;
    }

    fn ask(&mut self, cursor: Option<i64>) {
        self.wait = Wait::Page;
        self.tasks.push_back(Task::Search {
            run: Run(self.run),
            query: self.query.clone(),
            cursor,
        });
    }

    fn start_beside(&mut self, way: Way) {
        let at = match way {
            Way::Forward => self.current + 1,
            Way::Back => self.current.checked_sub(1).unwrap_or(usize::MAX),
        };
        self.start(at, way);
    }

    fn start(&mut self, at: usize, way: Way) {
        let left = self.locations.len();
        self.go(Walk { at, way, left });
    }

    /// Goes to a message, or to the one at the other end if there is none.
    fn go(&mut self, mut walk: Walk) {
        let last = self.locations.len().checked_sub(1);
        let (Some(last), Some(epoch), 1..) = (last, &self.epoch, walk.left) else {
            self.tasks.push_back(Task::Forget);
            self.wait = Wait::Nothing;
            self.selected = None;
            self.phase = Phase::Ready { at: 0, count: 0 };
            return;
        };
        self.phase = Phase::Loading;
        walk.left -= 1;
        walk.at = match walk.way {
            Way::Forward if walk.at > last => 0,
            _ => walk.at.min(last),
        };
        let Location { hit, target } = &self.locations[walk.at];
        let known = target.clone().filter(|target| self.has(target));
        if let Some(target) = known.or_else(|| self.target(*hit, true)) {
            return self.reach(walk, target);
        }
        let (epoch, seq) = (epoch.clone(), hit.seq);
        self.wait = Wait::Load(walk);
        self.tasks.push_back(Task::Load {
            run: Run(self.run),
            place: Place { epoch, seq },
        });
    }

    fn look_for_row(&mut self, walk: Walk) {
        let hit = self.locations[walk.at].hit;
        if let Some(target) = self.target(hit, false) {
            self.reach(walk, target);
        }
    }

    fn reach(&mut self, mut walk: Walk, target: Target) {
        // Other hits can be in the same message.
        let own = self.locations[walk.at].hit;
        let is_own =
            |hit: Hit| hit.role == own.role && hit.seq > target.before && hit.seq <= target.seq;
        let mut at = 0;
        self.locations.retain(|location| {
            at += 1;
            at - 1 == walk.at || !is_own(location.hit)
        });
        let is_same = |location: &Location| location.hit == own;
        walk.at = self.locations.iter().position(is_same).unwrap_or_default();
        self.locations[walk.at].target = Some(target.clone());
        self.selected = Some(target.id.clone());
        let which = match walk.way {
            Way::Forward => Which::At(0),
            Way::Back => Which::Last,
        };
        self.reveal(target.id, which, Wait::Reveal(walk));
    }

    fn reveal(&mut self, id: String, which: Which, wait: Wait) {
        self.phase = Phase::Loading;
        self.wait = wait;
        let run = Run(self.run);
        self.tasks.push_back(Task::Reveal { run, id, which });
    }

    /// The match is shown.
    fn settle(&mut self, shown: Revealed) {
        self.wait = Wait::Nothing;
        self.shown = Some(shown);
        self.locations[self.current].hit.count = shown.count;
        let count = |locations: &[Location]| -> usize {
            locations.iter().map(|location| location.hit.count).sum()
        };
        self.phase = Phase::Ready {
            at: count(&self.locations[..self.current]) + shown.at,
            count: count(&self.locations),
        };
    }

    fn history_epoch(&self) -> Option<&Arc<str>> {
        let coverage = self.history.chat.coverage.as_ref();
        coverage.map(|coverage| &coverage.epoch)
    }

    fn rows(&self) -> impl Iterator<Item = &Arc<Row>> {
        let rows = &self.history.chat.rows;
        rows.settled.iter().chain(&rows.live)
    }

    fn has(&self, target: &Target) -> bool {
        self.rows().any(|row| {
            let seq = row.position.as_ref().map(|position| position.seq);
            row.id == target.id && seq == Some(target.seq)
        })
    }

    /// The message with this number, or without `is_exact` the first of its kind after it. The daemon's messages can be
    /// parts of one that is shown as a whole.
    fn target(&self, hit: Hit, is_exact: bool) -> Option<Target> {
        let mut before = 0;
        for row in self.rows() {
            let Some(position) = &row.position else {
                continue;
            };
            if Some(&position.epoch) != self.epoch.as_ref() {
                continue;
            }
            let seq = position.seq;
            if seq < hit.seq {
                before = before.max(seq);
                continue;
            }
            let role = match row.content {
                Content::Prompt(_) => Some(Role::User),
                Content::Reply(_) => Some(Role::Assistant),
                _ => None,
            };
            if role == Some(hit.role) && (!is_exact || seq == hit.seq) {
                let id = row.id.clone();
                return Some(Target { id, seq, before });
            }
            // An answer is never one to a later prompt.
            if role == Some(Role::User) {
                return None;
            }
        }
        None
    }
}
