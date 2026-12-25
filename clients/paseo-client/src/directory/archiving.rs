//! Archiving agents, and taking that back.
//!
//! What the user wants shows at once, and goes to the daemon a moment later. The user can change
//! their mind at any time, also while a request is on its way: then the last word counts, and goes
//! out once the daemon has answered. A wish waits for a lost connection to come back. If the daemon
//! refuses, all is as before.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::{
    AgentUnarchiveRequestMessage, ArchiveAgentRequestMessage, CloseItemsRequestMessage,
    CloseItemsResponsePayload, RefreshAgentRequestMessage, SessionOutboundMessage,
};
use serde_json::Value;

use super::{Agent, Agents, Directory, Turn};
use crate::chat::Time;
use crate::connection::{Connection, QuestionId, State};
use crate::questions::{Failure, Question};
use crate::time::{Moment, Timers};

/// How long an agent that does not run stays with the client, so that a quick change of mind costs
/// nothing.
const MOMENT: Duration = Duration::from_millis(250);
/// How many agents one request archives.
const TOGETHER: usize = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    Active,
    Archived,
}

/// What the user wants of an agent.
#[derive(Debug, Clone)]
pub struct ArchiveWish {
    pub agent: String,
    pub wanted: Wanted,
    /// The daemon hears of it at once. To make an agent active always is at once.
    pub at_once: bool,
    /// An agent shows as active before the daemon agrees. As archived it always does.
    pub shows: bool,
    /// The agent as it was, for one that the directory does not have any more.
    pub was: Option<Arc<Agent>>,
}

impl ArchiveWish {
    pub fn new(agent: impl Into<String>, wanted: Wanted) -> Self {
        Self {
            agent: agent.into(),
            wanted,
            at_once: false,
            shows: true,
            was: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WishId(u64);

#[derive(Debug, Clone, PartialEq)]
pub enum WishNews {
    /// To make the agent active, the daemon loaded it again, and the provider has another history
    /// than the chat.
    Diverged,
    /// It is as the user wanted. If the user changed their mind, only the last wish hears it.
    Done,
    Refused(Failure),
    /// Nothing more comes, whatever became of it.
    Over,
}

/// The wishes that did not come true yet.
#[derive(Default)]
pub(super) struct Archiving {
    /// In the order in which the user wanted them.
    entries: Vec<(String, Entry)>,
    next: u64,
    timers: Timers<String>,
    attempts: Vec<Attempt>,
    refreshes: Vec<Refresh>,
    /// The connection was there when it was last heard of.
    is_connected: bool,
    /// How each agent was last, for as long as a wish is there.
    were: HashMap<String, Arc<Agent>>,
    news: Vec<(WishId, WishNews)>,
}

struct Entry {
    wanted: Wanted,
    /// The last one. The others wanted something of the agent before.
    wish: WishId,
    others: Vec<WishId>,
    at_once: bool,
    shows: bool,
    was: Option<Arc<Agent>>,
    archived_at: Option<String>,
    phase: Phase,
    /// The daemon may be further than the directory, which therefore proves nothing.
    is_uncertain: bool,
    rescue: Rescue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// It gives the user a moment.
    Waiting,
    Sent,
    /// The daemon agreed, and has yet to tell the directory.
    Agreed,
    /// It waits for the connection, or for a refresh.
    Held,
}

/// What happens after the daemon did not answer in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rescue {
    None,
    /// The directory asks what became of it.
    Refreshes,
    /// It was sent for the second and last time.
    Retried,
}

/// One wish as it was when it was sent.
#[derive(Clone)]
struct Item {
    agent: String,
    wanted: Wanted,
    wish: WishId,
    was: Option<Arc<Agent>>,
}

/// Wishes that are sent together. They end together too, although it can take several requests.
struct Attempt {
    items: Vec<Item>,
    /// The places in `items` for each request to come.
    steps: VecDeque<Step>,
    failed: HashMap<usize, Failure>,
    asked: Option<(QuestionId, Step)>,
}

enum Step {
    One(usize),
    /// Archives them.
    Many(Vec<usize>),
}

impl Step {
    fn places(&self) -> &[usize] {
        match self {
            Self::One(place) => std::slice::from_ref(place),
            Self::Many(places) => places,
        }
    }
}

/// A look at all agents, to see what became of wishes.
struct Refresh {
    why: Why,
    stage: Stage,
}

enum Why {
    /// The daemon did not answer in time.
    Late(Vec<(String, WishId)>),
    /// The connection is back.
    Back,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Only one looks for late wishes at a time.
    Queued,
    /// The usual refresh runs first.
    Waits,
    Asks(QuestionId),
}

impl Archiving {
    fn place(&self, agent: &str) -> Option<usize> {
        self.entries.iter().position(|(id, _)| id == agent)
    }

    fn entry(&mut self, agent: &str) -> Option<&mut Entry> {
        let mut entries = self.entries.iter_mut();
        entries.find(|(id, _)| id == agent).map(|(_, entry)| entry)
    }

    fn next_wish(&mut self) -> WishId {
        self.next += 1;
        WishId(self.next)
    }

    /// A wish that another one took the place of at once. It is over together with that one.
    fn wait_with(&mut self, agent: &str) -> WishId {
        let id = self.next_wish();
        match self.entry(agent) {
            Some(entry) => entry.others.push(id),
            None => self.news.push((id, WishNews::Over)),
        }
        id
    }

    /// Forgets a wish that came true or did not.
    fn end(&mut self, agent: &str, wish: WishId, news: WishNews) {
        let Some(place) = self.place(agent) else {
            return;
        };
        let (_, entry) = self.entries.remove(place);
        self.timers.cancel(&agent.to_owned());
        self.were.remove(agent);
        self.news.push((wish, news));
        let all = entry.others.into_iter().chain([entry.wish]);
        self.news.extend(all.map(|wish| (wish, WishNews::Over)));
    }

    fn item(&self, place: usize) -> Item {
        let (agent, entry) = &self.entries[place];
        Item {
            agent: agent.clone(),
            wanted: entry.wanted,
            wish: entry.wish,
            was: entry.was.clone(),
        }
    }

    pub fn wanted(&self) -> BTreeMap<String, Wanted> {
        let all = self.entries.iter();
        all.map(|(id, entry)| (id.clone(), entry.wanted)).collect()
    }

    /// The agents as the user wants them.
    pub fn show(&self, known: &Agents) -> Agents {
        let mut shown = known.clone();
        for (id, entry) in &self.entries {
            match entry.wanted {
                Wanted::Archived => {
                    if let Some(agent) = known.get(id).filter(|agent| !is_archived(agent)) {
                        shown.insert(archived(agent, entry.archived_at.clone()));
                    }
                }
                Wanted::Active if entry.shows => {
                    let known = known.get(id);
                    if let Some(agent) = known.or(entry.was.as_deref()) {
                        shown.insert(active(agent));
                    }
                }
                Wanted::Active => {}
            }
        }
        shown
    }
}

pub(super) fn is_archived(agent: &Agent) -> bool {
    agent.said.archived_at.iter().flatten().next().is_some()
}

fn archived(agent: &Agent, at: Option<String>) -> Agent {
    let mut agent = agent.clone();
    agent.turn = Turn::default();
    agent.stopping = None;
    agent.said.active_turn = Some(None);
    agent.said.next_turn_pending = None;
    agent.said.archived_at = Some(at);
    agent
}

fn active(agent: &Agent) -> Agent {
    let mut agent = agent.clone();
    agent.said.archived_at = Some(None);
    agent
}

fn is_connected(connection: &Connection) -> bool {
    connection.state() == &State::Connected
}

fn refused(error: &str, request: &str) -> Failure {
    Failure::Refused {
        error: error.into(),
        code: None,
        request: Some(request.into()),
        in_answer: true,
    }
}

/// What the interface asks for.
impl Directory {
    /// Archives an agent, or makes it active again.
    pub fn archive(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        wish: ArchiveWish,
    ) -> WishId {
        let (id, item) = self.take_wish(now, wish);
        if let Some(item) = item {
            self.send_one(now, connection, item);
        }
        self.pursue(now, connection);
        self.show();
        id
    }

    /// The same for several, with as few requests as possible.
    pub fn archive_all(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        wishes: Vec<ArchiveWish>,
    ) -> Vec<WishId> {
        // Of several for one agent, the last counts, in the place of the first.
        let mut last: Vec<ArchiveWish> = vec![];
        let mut agents = vec![];
        for wish in wishes {
            agents.push(wish.agent.clone());
            match last.iter_mut().find(|other| other.agent == wish.agent) {
                Some(other) => *other = wish,
                None => last.push(wish),
            }
        }
        let mut items = vec![];
        let mut own = HashMap::new();
        for wish in last {
            let agent = wish.agent.clone();
            let (id, item) = self.take_wish(now, wish);
            own.insert(agent, id);
            items.extend(item);
        }
        let mut ids: Vec<_> = agents
            .into_iter()
            .rev()
            .map(|agent| match own.remove(&agent) {
                Some(id) => id,
                None => self.archiving.wait_with(&agent),
            })
            .collect();
        ids.reverse();
        self.send_together(now, connection, items);
        self.pursue(now, connection);
        self.show();
        ids
    }

    /// Sends what waits for the user to change their mind. Call this before the app may stop.
    pub fn hurry_archiving(&mut self, now: Moment, connection: &mut Connection) {
        self.send_all(now, connection);
        self.pursue(now, connection);
        self.show();
    }

    /// What became of the wishes since the last call.
    pub fn take_wish_news(&mut self) -> Vec<(WishId, WishNews)> {
        std::mem::take(&mut self.archiving.news)
    }

    /// When [`Self::archiving_tick`] is due, on the steady clock.
    pub(super) fn archiving_wake_at(&self) -> Option<Duration> {
        self.archiving.timers.next()
    }

    pub(super) fn archiving_tick(&mut self, now: Moment, connection: &mut Connection) {
        while let Some(agent) = self.archiving.timers.take_due(now) {
            if !self.came_true(&agent)
                && let Some(place) = self.archiving.place(&agent)
            {
                let item = self.archiving.item(place);
                self.send_one(now, connection, item);
            }
        }
        self.pursue(now, connection);
        self.show();
    }
}

/// How a wish comes true.
impl Directory {
    /// What the daemon last said of an agent. `None` if that says nothing yet.
    fn observed(&self, agent: &str) -> Option<Wanted> {
        match self.known.get(agent) {
            Some(agent) if is_archived(agent) => Some(Wanted::Archived),
            Some(_) => Some(Wanted::Active),
            None => self.had_agents.then_some(Wanted::Archived),
        }
    }

    fn take_wish(&mut self, now: Moment, wish: ArchiveWish) -> (WishId, Option<Item>) {
        self.has_changed = true;
        let ArchiveWish { agent, wanted, .. } = wish;
        let observed = self.observed(&agent);
        let own = &mut self.archiving;
        let id = own.next_wish();
        let was = wish.was.or_else(|| self.known.all().get(&agent).cloned());
        let was = was.or_else(|| own.were.get(&agent).cloned());
        if let Some(was) = &was {
            own.were.insert(agent.clone(), was.clone());
        }
        let place = own.place(&agent);
        let before = place.map(|place| &own.entries[place].1);
        let archived_at = (wanted == Wanted::Archived).then(|| {
            let before = before.and_then(|entry| entry.archived_at.clone());
            before.unwrap_or_else(|| Time::from(now.wall).to_string())
        });
        let is_sent = before.is_some_and(|entry| entry.phase == Phase::Sent);
        let is_uncertain = before.is_some_and(|entry| {
            entry.is_uncertain || entry.phase == Phase::Agreed && entry.wanted != wanted
        });
        let is_true = !is_sent && !is_uncertain && observed == Some(wanted);
        if is_true && place.is_none() {
            own.news.push((id, WishNews::Over));
            return (id, None);
        }
        let mut entry = Entry {
            wanted,
            wish: id,
            others: vec![],
            at_once: wish.at_once || wanted == Wanted::Active,
            shows: wish.shows,
            was,
            archived_at,
            phase: if is_sent { Phase::Sent } else { Phase::Waiting },
            is_uncertain,
            rescue: Rescue::None,
        };
        let place = if let Some(place) = place {
            let known = &mut own.entries[place].1;
            entry.others = std::mem::take(&mut known.others);
            entry.others.push(known.wish);
            *known = entry;
            place
        } else {
            own.entries.push((agent.clone(), entry));
            own.entries.len() - 1
        };
        if is_true {
            own.end(&agent, id, WishNews::Done);
            return (id, None);
        }
        if is_sent {
            return (id, None);
        }
        own.timers.cancel(&agent);
        if own.entries[place].1.at_once {
            return (id, Some(own.item(place)));
        }
        own.timers.set(now, MOMENT, agent);
        (id, None)
    }

    /// Ends a wish if the directory shows that it came true.
    fn came_true(&mut self, agent: &str) -> bool {
        let observed = self.observed(agent);
        let Some(entry) = self.archiving.entry(agent) else {
            return false;
        };
        if entry.is_uncertain || observed != Some(entry.wanted) {
            return false;
        }
        let wish = entry.wish;
        self.archiving.end(agent, wish, WishNews::Done);
        self.has_changed = true;
        true
    }

    /// The daemon said something about an agent.
    pub(super) fn agent_changed(&mut self, agent: &str) {
        let entry = self.archiving.entry(agent);
        if entry.is_some_and(|entry| entry.phase != Phase::Sent) {
            self.came_true(agent);
        }
    }

    fn send_all(&mut self, now: Moment, connection: &mut Connection) {
        let mut ready = vec![];
        let agents = self.archiving.entries.iter();
        let agents: Vec<_> = agents.map(|(id, _)| id.clone()).collect();
        for agent in agents {
            let Some(entry) = self.archiving.entry(&agent) else {
                continue;
            };
            if !matches!(entry.phase, Phase::Waiting | Phase::Held) {
                continue;
            }
            entry.rescue = Rescue::None;
            self.archiving.timers.cancel(&agent);
            if !self.came_true(&agent)
                && let Some(place) = self.archiving.place(&agent)
            {
                ready.push(self.archiving.item(place));
            }
        }
        self.send_ready(now, connection, ready);
    }

    fn send_ready(&mut self, now: Moment, connection: &mut Connection, mut ready: Vec<Item>) {
        if ready.len() > 1 {
            self.send_together(now, connection, ready);
        } else if let Some(item) = ready.pop() {
            self.send_one(now, connection, item);
        }
    }

    fn send_one(&mut self, now: Moment, connection: &mut Connection, item: Item) {
        self.send(now, connection, vec![item], [Step::One(0)].into());
    }

    fn send_together(&mut self, now: Moment, connection: &mut Connection, items: Vec<Item>) {
        if items.is_empty() {
            return;
        }
        let (active, archived): (Vec<_>, Vec<_>) =
            (0..items.len()).partition(|place| items[*place].wanted == Wanted::Active);
        let active = active.into_iter().map(Step::One);
        let archived = archived.chunks(TOGETHER);
        let steps = active.chain(archived.map(|some| Step::Many(some.to_vec())));
        self.send(now, connection, items, steps.collect());
    }

    fn send(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        items: Vec<Item>,
        steps: VecDeque<Step>,
    ) {
        for item in &items {
            if let Some(entry) = self.archiving.entry(&item.agent) {
                entry.phase = Phase::Sent;
            }
            self.archiving.timers.cancel(&item.agent);
        }
        let attempt = Attempt {
            items,
            steps,
            failed: HashMap::new(),
            asked: None,
        };
        self.go_on(now, connection, attempt);
    }

    /// Asks for the next step of an attempt, or ends it.
    fn go_on(&mut self, now: Moment, connection: &mut Connection, mut attempt: Attempt) {
        while let Some(step) = attempt.steps.pop_front() {
            if is_connected(connection) {
                let question = ask(connection, &attempt.items, &step);
                attempt.asked = Some((connection.ask(now, question), step));
                return self.archiving.attempts.push(attempt);
            }
            for place in step.places() {
                let failure = Failure::Lost {
                    reason: "Host is disconnected".into(),
                    sent: false,
                };
                attempt.failed.insert(*place, failure);
            }
        }
        let mut late = vec![];
        for (place, item) in attempt.items.into_iter().enumerate() {
            match attempt.failed.remove(&place) {
                Some(failure) => {
                    let is_late = self.failed(now, connection, &item, failure);
                    late.extend(is_late.then_some((item.agent, item.wish)));
                }
                None => self.succeeded(now, connection, &item),
            }
        }
        if !late.is_empty() {
            let (why, stage) = (Why::Late(late), Stage::Queued);
            self.archiving.refreshes.push(Refresh { why, stage });
        }
    }

    /// Whether this answers one of the wishes. If so, it is done with.
    pub(super) fn hear_archiving(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: QuestionId,
        answer: &Result<Arc<SessionOutboundMessage>, Failure>,
    ) -> bool {
        let attempts = &mut self.archiving.attempts;
        let is_it = |one: &Attempt| one.asked.as_ref().is_some_and(|(asked, _)| *asked == id);
        let Some(place) = attempts.iter().position(is_it) else {
            return false;
        };
        let mut attempt = attempts.remove(place);
        if let Some((_, step)) = attempt.asked.take() {
            for place in step.places() {
                let item = &attempt.items[*place];
                let outcome = answer.as_ref().map_err(Failure::clone);
                if let Err(failure) = outcome.and_then(|message| self.commit(item, message)) {
                    attempt.failed.insert(*place, failure);
                }
            }
        }
        self.go_on(now, connection, attempt);
        true
    }

    /// Takes what an answer says of one agent.
    fn commit(&mut self, item: &Item, message: &SessionOutboundMessage) -> Result<(), Failure> {
        let agent = &item.agent;
        match message {
            SessionOutboundMessage::AgentArchived(answer) => {
                self.is_archived_now(agent, &answer.payload.archived_at);
            }
            SessionOutboundMessage::CloseItemsResponse(answer) => {
                let at = archived_at(&answer.payload, agent)?;
                self.is_archived_now(agent, at);
            }
            SessionOutboundMessage::AgentUnarchiveResponse(answer) => {
                let error = answer.payload.error.as_deref();
                if let Some(error) = error.filter(|error| !error.is_empty()) {
                    return Err(refused(error, "agent.unarchive.request"));
                }
                self.is_active_now(item);
            }
            SessionOutboundMessage::Status(answer) => {
                let has_diverged = answer.payload.extra.get("historyDiverged");
                if has_diverged == Some(&Value::Bool(true)) {
                    self.archiving.news.push((item.wish, WishNews::Diverged));
                }
                self.is_active_now(item);
            }
            _ => {}
        }
        Ok(())
    }

    fn is_archived_now(&mut self, agent: &str, at: &str) {
        *self.versions.entry(agent.into()).or_default() += 1;
        if Time::parse(at).is_some()
            && let Some(known) = self.known.get(agent)
        {
            let agent = archived(known, Some(at.into()));
            self.known.insert(agent);
            self.has_changed = true;
        }
    }

    fn is_active_now(&mut self, item: &Item) {
        let known = self.known.get(&item.agent);
        if known.is_some_and(|agent| !is_archived(agent)) {
            return;
        }
        let was = item.was.as_ref();
        let was = was.or_else(|| self.archiving.were.get(&item.agent));
        if let Some(agent) = known.or(was.map(|agent| &**agent)) {
            let agent = active(agent);
            self.known.insert(agent);
            self.has_changed = true;
        }
    }

    fn succeeded(&mut self, now: Moment, connection: &mut Connection, item: &Item) {
        let observed = self.observed(&item.agent);
        let Some(entry) = self.archiving.entry(&item.agent) else {
            return;
        };
        if entry.wanted == item.wanted {
            entry.is_uncertain = false;
            entry.rescue = Rescue::None;
            entry.phase = Phase::Agreed;
            self.came_true(&item.agent);
            return;
        }
        if observed != Some(item.wanted) {
            entry.is_uncertain = true;
        }
        self.send_other(now, connection, &item.agent);
    }

    /// Whether the daemon did not answer in time, so that a refresh has to tell what became of it.
    fn failed(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        item: &Item,
        failure: Failure,
    ) -> bool {
        let is_connected = is_connected(connection);
        let is_late = matches!(failure, Failure::TimedOut(_));
        let is_lost = matches!(failure, Failure::Lost { .. } | Failure::Closed);
        let Some(entry) = self.archiving.entry(&item.agent) else {
            return false;
        };
        let is_current = entry.wish == item.wish;
        if is_late && is_connected && is_current && entry.rescue == Rescue::None {
            entry.phase = Phase::Held;
            entry.rescue = Rescue::Refreshes;
            return true;
        }
        if is_lost || is_late && !is_connected {
            entry.rescue = Rescue::None;
            if entry.wanted == item.wanted {
                entry.phase = Phase::Held;
                self.came_true(&item.agent);
            } else {
                entry.is_uncertain = true;
                self.send_other(now, connection, &item.agent);
            }
        } else if is_current {
            self.has_changed = true;
            let news = WishNews::Refused(failure);
            self.archiving.end(&item.agent, item.wish, news);
        } else {
            self.send_other(now, connection, &item.agent);
        }
        false
    }

    /// The user wanted something else while a request was on its way.
    fn send_other(&mut self, now: Moment, connection: &mut Connection, agent: &str) {
        if self.came_true(agent) {
            return;
        }
        let Some(place) = self.archiving.place(agent) else {
            return;
        };
        let entry = &mut self.archiving.entries[place].1;
        if entry.at_once {
            let item = self.archiving.item(place);
            self.send_one(now, connection, item);
        } else {
            entry.phase = Phase::Waiting;
            self.archiving.timers.set(now, MOMENT, agent.into());
        }
    }
}

/// How the directory finds out what became of wishes.
impl Directory {
    /// The connection is back. What was held goes out once the directory is up to date.
    pub(super) fn archiving_came_back(&mut self) {
        self.archiving.is_connected = true;
        if !self.archiving.entries.is_empty() {
            let (why, stage) = (Why::Back, Stage::Waits);
            self.archiving.refreshes.push(Refresh { why, stage });
        }
    }

    /// Nothing asks for the agents any more, maybe because the connection is gone.
    pub(super) fn archiving_stopped(&mut self, now: Moment, connection: &mut Connection) {
        for refresh in std::mem::take(&mut self.archiving.refreshes) {
            self.refreshed(now, connection, refresh.why);
        }
        let is_connected = is_connected(connection);
        if std::mem::replace(&mut self.archiving.is_connected, is_connected) && !is_connected {
            self.send_all(now, connection);
        }
    }

    /// Goes on with the refreshes as far as possible.
    pub(super) fn pursue(&mut self, now: Moment, connection: &mut Connection) {
        while !self.archiving.refreshes.is_empty() {
            let is_busy = self.is_refreshing();
            let mut is_first = true;
            let place = self.archiving.refreshes.iter().position(|one| {
                let is_late = matches!(one.why, Why::Late(_));
                let is_next = is_late && std::mem::take(&mut is_first);
                match one.stage {
                    Stage::Queued => is_next,
                    Stage::Waits => !is_busy,
                    Stage::Asks(_) => false,
                }
            });
            let Some(place) = place else {
                return;
            };
            let is_connected = is_connected(connection);
            let is_queued = self.archiving.refreshes[place].stage == Stage::Queued;
            if is_queued && is_connected {
                self.archiving.refreshes[place].stage = Stage::Waits;
                continue;
            }
            let is_needed = is_connected && !self.archiving.entries.is_empty();
            let asked = is_needed.then(|| self.refresh_agents(now, connection));
            if let Some(id) = asked.flatten() {
                self.archiving.refreshes[place].stage = Stage::Asks(id);
            } else {
                let refresh = self.archiving.refreshes.remove(place);
                self.refreshed(now, connection, refresh.why);
            }
        }
    }

    /// The agents of a refresh for the wishes came, or do not come any more. `next` is the question
    /// for more of them.
    pub(super) fn heard_agents(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: QuestionId,
        next: Option<QuestionId>,
    ) {
        let refreshes = &mut self.archiving.refreshes;
        let is_it = |one: &Refresh| one.stage == Stage::Asks(id);
        let Some(place) = refreshes.iter().position(is_it) else {
            return;
        };
        if let Some(next) = next {
            refreshes[place].stage = Stage::Asks(next);
        } else {
            let refresh = refreshes.remove(place);
            self.refreshed(now, connection, refresh.why);
        }
    }

    fn refreshed(&mut self, now: Moment, connection: &mut Connection, why: Why) {
        let is_connected = is_connected(connection);
        let Why::Late(late) = why else {
            if is_connected {
                self.send_all(now, connection);
            }
            return;
        };
        let mut ready = vec![];
        for (agent, wish) in late {
            let entry = self.archiving.entry(&agent);
            let waits = |entry: &&mut Entry| {
                let is_held = entry.phase == Phase::Held && entry.rescue == Rescue::Refreshes;
                is_held && entry.wish == wish
            };
            if entry.filter(waits).is_none() || self.came_true(&agent) {
                continue;
            }
            let Some(place) = self.archiving.place(&agent) else {
                continue;
            };
            let entry = &mut self.archiving.entries[place].1;
            if is_connected {
                entry.rescue = Rescue::Retried;
                ready.push(self.archiving.item(place));
            } else {
                entry.rescue = Rescue::None;
            }
        }
        ready.sort_by_key(|item| self.archiving.place(&item.agent));
        self.send_ready(now, connection, ready);
    }
}

fn ask(connection: &Connection, items: &[Item], step: &Step) -> Question {
    let request_id = String::new();
    match step {
        Step::Many(places) => {
            let agents = places.iter().map(|place| items[*place].agent.clone());
            let mut question = Question::from(CloseItemsRequestMessage {
                r#type: Default::default(),
                agent_ids: Some(agents.collect()),
                terminal_ids: Some(vec![]),
                request_id,
            });
            let count = u64::try_from(places.len()).unwrap_or(u64::MAX);
            let patience = count.saturating_mul(5).saturating_add(15).clamp(60, 300);
            question.patience = Some(Duration::from_secs(patience));
            question
        }
        Step::One(place) => {
            let Item { agent, wanted, .. } = &items[*place];
            let agent_id = agent.clone();
            let server = connection.server();
            match wanted {
                Wanted::Archived => ArchiveAgentRequestMessage {
                    r#type: Default::default(),
                    agent_id,
                    request_id,
                }
                .into(),
                Wanted::Active if server.is_some_and(|server| server.can("unarchiveAgent")) => {
                    AgentUnarchiveRequestMessage {
                        r#type: Default::default(),
                        agent_id,
                        request_id,
                    }
                    .into()
                }
                Wanted::Active => RefreshAgentRequestMessage {
                    r#type: Default::default(),
                    agent_id,
                    request_id,
                }
                .into(),
            }
        }
    }
}

/// When the daemon archived one of several agents, or why it did not.
fn archived_at<'a>(answer: &'a CloseItemsResponsePayload, agent: &str) -> Result<&'a str, Failure> {
    let mut failed = answer.failed_agents.iter().flatten().rev();
    if let Some(failed) = failed.find(|failed| failed.agent_id == agent) {
        return Err(refused(&failed.error, "close_items_request"));
    }
    let mut agents = answer.agents.iter().rev();
    let found = agents.find(|found| found.agent_id == agent);
    let found = found.map(|found| &*found.archived_at);
    found.ok_or_else(|| refused("Failed to archive agent", "close_items_request"))
}
