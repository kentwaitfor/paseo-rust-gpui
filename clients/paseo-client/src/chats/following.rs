//! Which chats the daemon tells about, and what each of them still misses.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::{
    AgentTimelineCursor, SetAgentTimelineSubscriptionRequestMessage,
    SetAgentTimelineSubscriptionResponseMessagePayload as Granted, TimelineFreshness,
};

use super::asking::{Asked, For};
use super::{Around, Chats, FirstPage, Outcome};
use crate::chat::{KeptChat, Page, Place, Row};
use crate::connection::{Connection, SubscriptionId};
use crate::directory::{Directory, Turn};
use crate::questions::Failure;
use crate::time::{Moment, Timers};

/// How long a chat that opens says nothing about loading. Mostly the answer is there before.
const QUIET: Duration = Duration::from_millis(500);

/// How many hidden chats catch up at the same time.
const MOST_HIDDEN: usize = 2;

/// How much a chat is up to date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Ready,
    /// Nobody knows yet whether anything is missing. It is too early to say so.
    Checking,
    /// The same, after the connection was lost.
    Reattaching,
    Pending,
    Failed(Failure),
    /// The user asked to try again. This is why, if it failed in this chat.
    Retrying(Option<Failure>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Request {
    pub asked: Asked,
    /// It asks for what is missing in the middle of the chat.
    is_gap: bool,
}

#[derive(Debug, Clone)]
struct CatchUp {
    /// No other one ever has it.
    number: u64,
    step: Step,
}

#[derive(Debug, Clone)]
enum Step {
    Running(Request),
    Complete,
    Failed(Request),
}

/// Why the daemon was asked whether a chat is up to date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    Open,
    Reconnect,
    /// The app is in front again.
    Resume,
}

#[derive(Debug, Clone, Copy)]
struct Check {
    reason: Reason,
    is_quiet: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Timer {
    Check(String),
    Opening(String),
}

/// A set of chats that the daemon was asked to tell about.
#[derive(Debug)]
struct Watch {
    id: SubscriptionId,
    /// Goes on until the daemon answers to this one, so that nothing is lost in between.
    replaces: Option<SubscriptionId>,
    generation: u64,
    agents: BTreeSet<String>,
    checked: Vec<String>,
    /// The versions of the agents in the directory when it was asked.
    versions: HashMap<String, u64>,
}

#[derive(Default)]
pub(super) struct Following {
    /// What each part of the interface shows.
    viewers: HashMap<String, BTreeSet<String>>,
    /// Chats come in only by being shown, because the daemon may start an agent to tell about it.
    opened: BTreeSet<String>,
    desired: BTreeSet<String>,
    /// What the daemon agreed to tell about.
    granted: BTreeSet<String>,
    catch_ups: HashMap<String, CatchUp>,
    last_number: u64,
    /// The chats of all catch-ups that still wait for an answer, also of those given up.
    in_flight: HashMap<u64, String>,
    /// What has to be asked for as soon as it can be.
    waiting: HashMap<String, Request>,
    /// The chats that are not up to date.
    owed: HashSet<String>,
    failures: HashMap<String, Failure>,
    retried: HashSet<String>,
    /// Nothing is asked for in these chats before the daemon says whether anything is missing.
    checks: HashMap<String, Check>,
    /// Chats that just opened and for which there is nothing to check.
    opening: HashSet<String>,
    pub timers: Timers<Timer>,
    is_in_back: bool,
    is_connected: bool,
    watches: Vec<Watch>,
    /// The last one that was asked for, and its generation.
    current: Option<(SubscriptionId, u64)>,
    /// Changes with what is wanted, and with the connection.
    generation: u64,
    was_refused: bool,
    owes_check: bool,
    /// The daemon has to hear of a change once all of it is known.
    is_due: bool,
    disk: Disk,
}

/// What of the chats was read from the disk. A chat first shows what is there, and then only asks
/// for the rest.
#[derive(Default)]
struct Disk {
    is_used: bool,
    /// Asked for with [`Chats::take_reads`].
    reads: Vec<String>,
    reading: HashMap<String, Reading>,
    read: HashSet<String>,
    /// The daemon hears of the chats once all of them are read.
    is_awaited: bool,
}

/// A chat that is being read from the disk.
struct Reading {
    /// The rows that were there before, if there were any.
    before: Vec<Arc<Row>>,
    /// The chat was brought up to date meanwhile. A turn that the disk still has is over.
    is_settled: bool,
}

fn can_check(connection: &Connection) -> bool {
    let server = connection.server();
    server.is_some_and(|server| server.can("timelineFreshnessCheck"))
}

impl Following {
    pub fn desired(&self) -> &BTreeSet<String> {
        &self.desired
    }

    fn visible(&self) -> BTreeSet<String> {
        self.viewers.values().flatten().cloned().collect()
    }

    pub fn is_visible(&self, agent: &str) -> bool {
        self.viewers.values().any(|agents| agents.contains(agent))
    }

    fn can_catch_up(&self, agent: &str) -> bool {
        self.is_connected && self.desired.contains(agent) && self.granted.contains(agent)
    }

    fn owns(&self, agent: &str, number: u64) -> bool {
        self.can_catch_up(agent) && self.is_last(agent, number)
    }

    fn is_last(&self, agent: &str, number: u64) -> bool {
        let last = self.catch_ups.get(agent);
        last.is_some_and(|last| last.number == number)
    }

    fn begin(&mut self, agent: &str, step: Step) -> u64 {
        self.last_number += 1;
        let number = self.last_number;
        self.catch_ups
            .insert(agent.into(), CatchUp { number, step });
        number
    }

    fn cancel(&mut self, agent: &str) {
        self.catch_ups.remove(agent);
        self.waiting.remove(agent);
    }

    /// Hidden chats let those that are shown go first.
    fn waits_for_visible(&self, agent: &str) -> bool {
        if self.is_in_back || self.catch_ups.contains_key(agent) || self.is_visible(agent) {
            return false;
        }
        self.visible().iter().any(|shown| {
            let step = self.catch_ups.get(shown).map(|one| &one.step);
            self.desired.contains(shown) && matches!(step, None | Some(Step::Running(_)))
        })
    }

    fn has_too_many_hidden(&self, agent: &str) -> bool {
        let hidden = |agent: &&String| !self.is_visible(agent);
        !self.is_visible(agent) && self.in_flight.values().filter(hidden).count() >= MOST_HIDDEN
    }

    fn start_check(&mut self, agent: &str, reason: Reason) {
        self.checks.entry(agent.into()).or_insert(Check {
            reason,
            is_quiet: true,
        });
    }

    fn end_check(&mut self, agent: &str) {
        self.checks.remove(agent);
        self.timers.cancel(&Timer::Check(agent.into()));
    }

    fn start_opening(&mut self, now: Moment, agent: &str) {
        if self.opening.insert(agent.into()) {
            self.timers.set(now, QUIET, Timer::Opening(agent.into()));
        }
    }

    fn end_opening(&mut self, agent: &str) {
        self.opening.remove(agent);
        self.timers.cancel(&Timer::Opening(agent.into()));
    }

    /// The question about these chats goes out now. Only a chat that opens says when it takes long:
    /// after a lost connection that shows anyway, and otherwise nothing is likely to be missing.
    fn ask_about(&mut self, now: Moment, checked: &[String]) {
        for agent in checked {
            self.end_opening(agent);
            self.start_check(agent, Reason::Open);
            let timer = Timer::Check(agent.clone());
            if self.checks[agent].reason == Reason::Open
                && self.checks[agent].is_quiet
                && !self.timers.is_set(&timer)
            {
                self.timers.set(now, QUIET, timer);
            }
        }
        let others: Vec<_> = (self.checks.iter())
            .filter(|(agent, _)| !checked.contains(agent))
            .map(|(agent, check)| (agent.clone(), *check))
            .collect();
        for (agent, check) in others {
            self.end_check(&agent);
            if check.reason == Reason::Open && check.is_quiet {
                self.start_opening(now, &agent);
            }
        }
    }

    /// Whether the daemon knows already what is wanted. An answer for an earlier generation is not
    /// heard, even if it was about the same chats.
    fn is_covered(&self) -> bool {
        !self.was_refused
            && !self.owes_check
            && match self.current {
                Some((_, generation)) => generation == self.generation,
                None => self.desired.is_empty(),
            }
    }
}

impl Chats {
    /// Says which chats a part of the interface shows now. A chat opens this way.
    pub fn show(
        &mut self,
        around: &mut Around<'_>,
        viewer: &str,
        agents: impl IntoIterator<Item = String>,
    ) {
        let before = self.following.visible();
        let agents: BTreeSet<_> = agents.into_iter().filter(|id| !id.is_empty()).collect();
        self.following.opened.extend(agents.iter().cloned());
        if agents.is_empty() {
            self.following.viewers.remove(viewer);
        } else {
            self.following.viewers.insert(viewer.into(), agents.clone());
        }
        self.publish(around);
        if !self.following.is_in_back {
            for agent in agents.difference(&before) {
                self.retry_failed(around, agent);
            }
        }
        self.start_granted(around);
        self.release_unwanted(around.directory);
        self.reconcile_if_due(around);
    }

    /// From now on, every chat is first read from the disk. Ask [`Self::take_reads`] for which.
    pub fn read_from_disk(&mut self) {
        self.following.disk.is_used = true;
    }

    /// The chats to read from the disk. Give each to [`Self::restore`], also if nothing is there.
    pub fn take_reads(&mut self) -> Vec<String> {
        std::mem::take(&mut self.following.disk.reads)
    }

    /// Whether the chat has to wait for the disk.
    fn read_first(&mut self, agent: &str, directory: &mut Directory) -> bool {
        let disk = &mut self.following.disk;
        if !disk.is_used || disk.read.contains(agent) {
            return false;
        }
        if disk.reading.contains_key(agent) {
            return true;
        }
        let open = self.open.get(agent);
        if open.is_some_and(|open| open.is_synced) {
            disk.read.insert(agent.into());
            return false;
        }
        directory.seek(agent);
        let settled = open.map(|open| open.chat.rows.settled.clone());
        let reading = Reading {
            before: settled.unwrap_or_default(),
            is_settled: false,
        };
        disk.reading.insert(agent.into(), reading);
        disk.reads.push(agent.into());
        true
    }

    /// Shows what the disk has of a chat, and then asks the daemon for the rest.
    pub fn restore(&mut self, around: &mut Around<'_>, agent: &str, kept: Option<&KeptChat>) {
        let Some(reading) = self.following.disk.reading.remove(agent) else {
            // The user left the chat before it was read.
            if kept.is_some() && !self.is_wanted(around.directory, agent) {
                self.has_changed |= self.open.remove(agent).is_some();
            }
            return;
        };
        if let Some(kept) = kept {
            self.show_kept(agent, kept, &reading);
        }
        self.release_unwanted(around.directory);
        self.following.disk.read.insert(agent.into());
        let request = self.following.waiting.get(agent).cloned();
        let replaces = request.is_some();
        self.start(around, agent, request, replaces);
        let own = &mut self.following;
        let is_reading = |agent| own.disk.reading.contains_key(agent);
        if own.disk.is_awaited && !own.desired.iter().any(is_reading) {
            own.disk.is_awaited = false;
            self.reconcile(around);
        }
    }

    fn show_kept(&mut self, agent: &str, kept: &KeptChat, reading: &Reading) {
        if let Some(open) = self.open.get(agent) {
            let rows = &open.chat.rows.settled;
            let is_same = rows.len() == reading.before.len()
                && rows
                    .iter()
                    .zip(&reading.before)
                    .all(|(now, before)| Arc::ptr_eq(now, before));
            // Without a place, nobody knows how the kept rows go with those that came since.
            if open.is_synced || open.kept.is_some() || kept.stretch.is_none() && !is_same {
                return;
            }
        }
        let open = self.change(agent);
        let confirmed = open.chat.put_before(kept, &open.sending);
        open.sending.retain(|id| !confirmed.contains(id));
        open.kept.clone_from(&open.chat.coverage);
        open.has_older = kept.has_older;
        open.has_newer = false;
        open.tasks = open.chat.rows.last_tasks();
        if kept.unsettled.is_some() && !reading.is_settled {
            open.unsettled.clone_from(&kept.unsettled);
        }
    }

    /// Closes every chat that has no tab any more. It opens none, because tabs come back when the
    /// app starts, and the user may not look at them for days.
    pub fn keep_open(&mut self, around: &mut Around<'_>, tabs: &BTreeSet<String>) {
        let count = self.following.opened.len();
        self.following.opened.retain(|agent| tabs.contains(agent));
        if self.following.opened.len() != count {
            self.publish(around);
            self.reconcile_if_due(around);
        }
    }

    /// Whether the user can see the app.
    pub fn set_in_front(&mut self, around: &mut Around<'_>, is_in_front: bool) {
        if self.following.is_in_back != is_in_front {
            return;
        }
        self.following.is_in_back = !is_in_front;
        self.publish(around);
        if is_in_front {
            self.check_visible(around);
        } else {
            self.start_granted(around);
        }
        self.reconcile_if_due(around);
    }

    fn check_visible(&mut self, around: &mut Around<'_>) {
        let can_check = self.following.is_connected && can_check(around.connection);
        for agent in self.following.visible() {
            if self.following.failures.contains_key(&agent) {
                self.retry_failed(around, &agent);
                continue;
            }
            self.owe(around, &agent);
            let own = &mut self.following;
            let last = own.catch_ups.get(&agent).map(|one| &one.step);
            if can_check
                && matches!(last, Some(Step::Complete))
                && !own.waiting.contains_key(&agent)
                && self.end_of(&agent).is_some()
            {
                let own = &mut self.following;
                own.catch_ups.remove(&agent);
                own.start_check(&agent, Reason::Resume);
                own.owes_check = true;
                continue;
            }
            self.start(around, &agent, None, true);
        }
        if self.following.owes_check {
            self.following.generation += 1;
            self.reconcile_soon(around);
        }
    }

    /// Tries again to bring a chat up to date, after it failed.
    pub fn retry(&mut self, around: &mut Around<'_>, agent: &str) {
        let own = &mut self.following;
        if !own.is_connected || !own.desired.contains(agent) || own.retried.contains(agent) {
            return;
        }
        let last = own.catch_ups.get(agent).map(|one| &one.step);
        if !own.was_refused && !matches!(last, Some(Step::Failed(_))) {
            return;
        }
        own.retried.insert(agent.into());
        self.has_changed = true;
        if self.following.was_refused {
            self.reconcile(around);
        } else {
            self.retry_failed(around, agent);
        }
    }

    pub fn status(&self, connection: &Connection, agent: &str) -> Status {
        let own = &self.following;
        if own.retried.contains(agent) {
            return Status::Retrying(own.failures.get(agent).cloned());
        }
        if let Some(failure) = own.failures.get(agent) {
            return Status::Failed(failure.clone());
        }
        let is_desired = own.desired.contains(agent);
        if is_desired && !own.owed.contains(agent) {
            return Status::Ready;
        }
        // The interface can ask before the connection or the chat is known here.
        match own.checks.get(agent) {
            Some(check) if check.reason == Reason::Reconnect => Status::Reattaching,
            Some(check) if check.is_quiet => Status::Checking,
            Some(_) => Status::Pending,
            None if own.opening.contains(agent) => Status::Checking,
            None if !can_check(connection) => Status::Pending,
            None if !own.is_connected => Status::Reattaching,
            None if is_desired => Status::Pending,
            None => Status::Checking,
        }
    }

    pub fn wake_at(&self) -> Option<Duration> {
        self.following.timers.next()
    }

    /// Call this at [`Self::wake_at`].
    pub fn tick(&mut self, now: Moment) {
        while let Some(timer) = self.following.timers.take_due(now) {
            match timer {
                Timer::Check(agent) => {
                    if let Some(check) = self.following.checks.get_mut(&agent) {
                        check.is_quiet = false;
                    }
                }
                Timer::Opening(agent) => {
                    self.following.opening.remove(&agent);
                }
            }
            self.has_changed = true;
        }
    }

    pub(super) fn set_connected(&mut self, around: &mut Around<'_>, is_connected: bool) {
        if self.following.is_connected == is_connected {
            return;
        }
        self.following.is_connected = is_connected;
        self.has_changed = true;
        if is_connected {
            let own = &mut self.following;
            if can_check(around.connection) {
                for agent in own.desired.clone() {
                    if own.owed.contains(&agent) {
                        own.start_check(&agent, Reason::Reconnect);
                    }
                }
            }
            own.generation += 1;
            self.reconcile(around);
            return;
        }
        for agent in self.following.desired.clone() {
            if !self.following.owed.contains(&agent) {
                self.owe(around, &agent);
            }
            self.following.failures.remove(&agent);
            self.following.retried.remove(&agent);
            self.following.cancel(&agent);
        }
        let own = &mut self.following;
        for watch in own.watches.drain(..) {
            for id in watch.replaces.into_iter().chain([watch.id]) {
                around.connection.unsubscribe(around.now, id);
            }
        }
        own.current = None;
        own.granted.clear();
        own.generation += 1;
        own.owes_check = false;
        own.is_due = false;
        own.checks.clear();
        own.opening.clear();
        own.timers = Timers::default();
    }

    /// Makes the wanted chats those that were opened and are still of use.
    pub(super) fn publish(&mut self, around: &mut Around<'_>) {
        let visible = self.following.visible();
        let own = &mut self.following;
        let disk = &mut own.disk;
        own.opened.retain(|agent| {
            let stays = visible.contains(agent) || !around.directory.is_archived(agent);
            if !stays {
                disk.read.remove(agent);
                disk.reading.remove(agent);
            }
            stays
        });
        let next: BTreeSet<_> = own.opened.union(&visible).cloned().collect();
        if next == own.desired {
            return;
        }
        let before = std::mem::replace(&mut own.desired, next.clone());
        for agent in before.difference(&next) {
            let own = &mut self.following;
            own.cancel(agent);
            own.end_check(agent);
            own.end_opening(agent);
            own.owed.remove(agent);
            own.failures.remove(agent);
            own.retried.remove(agent);
            self.hold_turn(around, agent);
        }
        for agent in next.difference(&before) {
            self.owe(around, agent);
            let own = &mut self.following;
            own.failures.remove(agent);
            own.retried.remove(agent);
            if own.is_connected && can_check(around.connection) {
                own.start_check(agent, Reason::Open);
            }
            self.read_first(agent, around.directory);
        }
        self.following.generation += 1;
        self.has_changed = true;
        self.reconcile_soon(around);
    }

    fn owe(&mut self, around: &Around<'_>, agent: &str) {
        self.following.owed.insert(agent.into());
        if let Some(reading) = self.following.disk.reading.get_mut(agent) {
            reading.is_settled = false;
        }
        self.hold_turn(around, agent);
        self.has_changed = true;
    }

    /// From now on, the chat can miss the end of the turn that runs.
    fn hold_turn(&mut self, around: &Around<'_>, agent: &str) {
        if let Some(Turn::Open(turn)) = around.directory.turn(agent) {
            self.change(agent).unsettled = Some(turn.clone());
        }
    }

    fn settle_turn(&mut self, agent: &str) {
        if let Some(reading) = self.following.disk.reading.get_mut(agent) {
            reading.is_settled = true;
        }
        let held = self.open.get(agent).filter(|one| one.unsettled.is_some());
        if held.is_some() {
            self.change(agent).unsettled = None;
        }
    }

    fn is_ready(&mut self, agent: &str) {
        let own = &mut self.following;
        own.end_opening(agent);
        own.owed.remove(agent);
        own.failures.remove(agent);
        own.retried.remove(agent);
        self.settle_turn(agent);
        self.has_changed = true;
    }

    fn has_failed(&mut self, agent: &str, failure: &Failure) {
        let own = &mut self.following;
        own.end_opening(agent);
        own.owed.remove(agent);
        own.retried.remove(agent);
        own.failures.insert(agent.into(), failure.clone());
        self.settle_turn(agent);
        self.has_changed = true;
    }

    /// The daemon hears of a change after the interface said all of it.
    fn reconcile_soon(&mut self, around: &mut Around<'_>) {
        if can_check(around.connection) {
            self.following.is_due = true;
        } else {
            self.reconcile(around);
        }
    }

    pub(super) fn reconcile_if_due(&mut self, around: &mut Around<'_>) {
        if std::mem::take(&mut self.following.is_due) {
            self.reconcile(around);
        }
    }

    /// Asks the daemon to tell about the wanted chats, and whether anything is missing in those
    /// that are here already.
    fn reconcile(&mut self, around: &mut Around<'_>) {
        if !self.following.is_connected || self.following.is_covered() {
            return;
        }
        let own = &mut self.following;
        let is_reading = |agent| own.disk.reading.contains_key(agent);
        if can_check(around.connection) && own.desired.iter().any(is_reading) {
            own.disk.is_awaited = true;
            return;
        }
        own.was_refused = false;
        own.owes_check = false;
        let agents = own.desired.clone();
        let ends: Option<Vec<_>> = can_check(around.connection).then(|| {
            let is_unknown = |agent: &&String| {
                !self.following.catch_ups.contains_key(*agent)
                    && !self.following.waiting.contains_key(*agent)
            };
            let ends = agents.iter().filter(is_unknown).filter_map(|agent| {
                let end = self.end_of(agent)?;
                let cursor = AgentTimelineCursor {
                    epoch: end.epoch.to_string(),
                    seq: end.seq,
                };
                Some((agent.clone(), cursor))
            });
            ends.collect()
        });
        let checked: Vec<_> = (ends.iter().flatten())
            .map(|(agent, _)| agent.clone())
            .collect();
        self.following.ask_about(around.now, &checked);
        self.has_changed = true;
        let question = SetAgentTimelineSubscriptionRequestMessage {
            r#type: Default::default(),
            agent_ids: agents.iter().cloned().collect(),
            request_id: String::new(),
            cursors: ends.map(|ends| ends.into_iter().collect()),
        };
        let id = around.connection.subscribe(around.now, question);
        let versions = agents
            .iter()
            .map(|agent| (agent.clone(), around.directory.version(agent)))
            .collect();
        let own = &mut self.following;
        own.watches.push(Watch {
            id,
            replaces: own.current.map(|(id, _)| id),
            generation: own.generation,
            agents,
            checked,
            versions,
        });
        own.current = Some((id, own.generation));
    }

    pub(super) fn is_watch(&self, id: SubscriptionId) -> bool {
        self.following.watches.iter().any(|watch| watch.id == id)
    }

    /// The daemon answered to a set of chats.
    pub(super) fn watched(
        &mut self,
        around: &mut Around<'_>,
        id: SubscriptionId,
        answer: Result<&Granted, Failure>,
    ) {
        let own = &mut self.following;
        let Some(watch) = own.watches.iter_mut().find(|watch| watch.id == id) else {
            return;
        };
        let generation = watch.generation;
        let agents = watch.agents.clone();
        let checked = std::mem::take(&mut watch.checked);
        let versions = std::mem::take(&mut watch.versions);
        // An old set that waits for its own answer gives up, and with it the one before it.
        let mut replaced = watch.replaces.take();
        while let Some(old) = replaced {
            around.connection.unsubscribe(around.now, old);
            let place = own.watches.iter().position(|watch| watch.id == old);
            replaced = place.and_then(|place| own.watches.remove(place).replaces);
        }
        if answer.is_err() {
            own.watches.retain(|watch| watch.id != id);
        }
        for (agent, said) in answer.iter().flat_map(|said| said.agents.iter().flatten()) {
            if let Some(version) = versions.get(agent) {
                around.directory.take_agent(*version, said);
            }
        }
        // One of them can be archived. Then this answer is for an old set.
        self.publish(around);
        self.release_unwanted(around.directory);
        let own = &mut self.following;
        if generation != own.generation {
            return;
        }
        let granted = match answer {
            Ok(granted) => granted,
            // Unless the daemon said no, the connection ends here, and that is what counts.
            Err(failure) if !matches!(failure, Failure::Refused { .. }) => return,
            Err(failure) => {
                own.was_refused = true;
                own.granted.clear();
                for agent in &checked {
                    own.end_check(agent);
                }
                for agent in &agents {
                    self.following.cancel(agent);
                    self.has_failed(agent, &failure);
                }
                return;
            }
        };
        own.granted = agents;
        for agent in &checked {
            let own = &mut self.following;
            own.end_check(agent);
            let said = granted.timelines.as_ref().and_then(|all| all.get(agent));
            // A gap that was found in the meantime still has to be closed.
            if said == Some(&TimelineFreshness::Current) && !own.waiting.contains_key(agent) {
                own.begin(agent, Step::Complete);
                self.is_current(around, agent);
                self.is_ready(agent);
            }
        }
        self.has_changed = true;
        self.start_granted(around);
    }

    /// Takes it as if the daemon had sent an empty page after the last row.
    fn is_current(&mut self, around: &mut Around<'_>, agent: &str) {
        use paseo_protocol::{
            FetchAgentTimelineResponseMessagePayloadDirection as Direction,
            FetchAgentTimelineResponseMessagePayloadProjection as Projection,
            FetchAgentTimelineResponseMessagePayloadWindow as Window,
        };
        let Some(end) = self.end_of(agent) else {
            return;
        };
        let page = Page {
            request_id: String::new(),
            agent_id: agent.into(),
            agent: None,
            direction: Direction::After,
            projection: Projection::Projected,
            epoch: end.epoch.to_string(),
            reset: false,
            stale_cursor: false,
            gap: false,
            window: Window {
                min_seq: 0,
                max_seq: end.seq,
                next_seq: end.seq + 1,
            },
            start_cursor: None,
            end_cursor: None,
            has_older: false,
            has_newer: false,
            merge_window: None,
            entries: vec![],
            retirements: None,
            active_segment_start_seq: None,
            error: None,
        };
        if let Some(place) = self.apply(around.directory, &page) {
            self.recover(around, agent, place);
        }
    }

    /// Up to where the chat is there, once it had its first page or was read from the disk.
    fn end_of(&self, agent: &str) -> Option<Place> {
        let open = self.open.get(agent)?;
        let own = open.chat.coverage.as_ref().filter(|_| open.is_synced);
        Some(open.kept.as_ref().or(own)?.end_place())
    }

    /// A number is missing. Asks for everything after this place.
    pub(super) fn recover(&mut self, around: &mut Around<'_>, agent: &str, after: Place) {
        let own = &self.following;
        let last = own.catch_ups.get(agent).map(|one| &one.step);
        if !own.desired.contains(agent) || matches!(last, Some(Step::Failed(_))) {
            return;
        }
        let request = Request {
            asked: Asked::After(after),
            is_gap: true,
        };
        self.start(around, agent, Some(request), true);
    }

    fn retry_failed(&mut self, around: &mut Around<'_>, agent: &str) {
        let last = self.following.catch_ups.get(agent).map(|one| &one.step);
        if let Some(Step::Failed(request)) = last {
            let request = request.clone();
            self.start(around, agent, Some(request), true);
        }
    }

    fn start_granted(&mut self, around: &mut Around<'_>) {
        let own = &self.following;
        let (shown, hidden): (Vec<_>, Vec<_>) =
            (own.granted.iter().cloned()).partition(|agent| own.is_visible(agent));
        for agent in shown.into_iter().chain(hidden) {
            let request = self.following.waiting.get(&agent).cloned();
            match self.following.catch_ups.get(&agent).map(|one| &one.step) {
                Some(Step::Running(_)) => {}
                Some(_) if request.is_none() => {}
                _ => {
                    let replaces = request.is_some();
                    self.start(around, &agent, request, replaces);
                }
            }
        }
    }

    /// Without a request, it asks for all that came after what is there. `replaces` says that a
    /// catch-up that ran before is not enough.
    fn start(
        &mut self,
        around: &mut Around<'_>,
        agent: &str,
        request: Option<Request>,
        replaces: bool,
    ) {
        let end = self.end_of(agent);
        let own = &mut self.following;
        if own.checks.contains_key(agent)
            || !own.can_catch_up(agent)
            || own.waits_for_visible(agent)
        {
            own.waiting
                .extend(request.map(|request| (agent.into(), request)));
            return;
        }
        if self.read_first(agent, around.directory) {
            self.following
                .waiting
                .extend(request.map(|request| (agent.into(), request)));
            return;
        }
        let own = &mut self.following;
        let has_request = request.is_some();
        let next = match request {
            Some(Request { asked, is_gap }) => Request {
                asked: past(asked, end.as_ref()),
                is_gap,
            },
            None => Request {
                asked: end.clone().map_or(Asked::Tail, Asked::After),
                is_gap: false,
            },
        };
        let last = own.catch_ups.get(agent).map(|one| &one.step);
        let had_failed = matches!(last, Some(Step::Failed(_)));
        match last {
            Some(_) if !replaces => return,
            Some(Step::Running(running)) if running.asked == next.asked => return,
            Some(Step::Running(running)) if running.asked == Asked::Tail => {
                own.waiting.insert(agent.into(), next);
                return;
            }
            _ => {}
        }
        if own.has_too_many_hidden(agent) {
            if has_request {
                own.waiting.insert(agent.into(), next);
            }
            return;
        }
        let number = own.begin(agent, Step::Running(next.clone()));
        own.waiting.remove(agent);
        own.in_flight.insert(number, agent.into());
        if had_failed && !own.retried.contains(agent) {
            own.failures.remove(agent);
            self.owe(around, agent);
        }
        let may_overflow = !next.is_gap || end.is_none();
        self.ask_page(around, agent, number, next, may_overflow);
    }

    fn ask_page(
        &mut self,
        around: &mut Around<'_>,
        agent: &str,
        number: u64,
        request: Request,
        may_overflow: bool,
    ) {
        let is_first = self.open.get(agent).is_none_or(|open| !open.is_synced);
        let asked = request.asked.clone();
        if is_first {
            let first = match asked {
                Asked::After(_) => FirstPage::After,
                _ => FirstPage::Newest,
            };
            self.loading.entry(agent.into()).or_insert(first);
        }
        let may_overflow = may_overflow && matches!(asked, Asked::After(_));
        let reason = For::CatchUp {
            number,
            request,
            may_overflow,
            is_first,
        };
        self.fetch(around, agent, asked, reason);
    }

    /// A page of a catch-up came, and was taken or not.
    pub(super) fn caught_up(
        &mut self,
        around: &mut Around<'_>,
        agent: &str,
        (number, request): (u64, Request),
        answer: Result<(Outcome, &Page), Failure>,
    ) {
        let answer = answer.and_then(|(outcome, page)| {
            if page.has_newer && page.end_cursor.is_none() && outcome == Outcome::Taken {
                return Err(Failure::NoEnd(agent.into()));
            }
            Ok((outcome, page))
        });
        match answer {
            Err(failure) => {
                // It is heard even if the chat is not wanted right now.
                if self.following.is_last(agent, number) {
                    let own = &mut self.following;
                    own.waiting.remove(agent);
                    let step = Step::Failed(request);
                    own.catch_ups.insert(agent.into(), CatchUp { number, step });
                    self.has_failed(agent, &failure);
                }
            }
            Ok(_) if !self.following.owns(agent, number) => {}
            Ok((Outcome::Overflows, _)) => {
                self.forced.insert(agent.into());
                let reason = For::Newest { number, request };
                self.fetch(around, agent, Asked::Tail, reason);
                return;
            }
            Ok((Outcome::Taken, page)) if page.has_newer => {
                let end = page.end_cursor.as_ref().map(|end| Place {
                    epoch: end.epoch.as_str().into(),
                    seq: end.seq,
                });
                let next = end.map_or(Asked::Tail, Asked::After);
                let next = Request {
                    asked: past(next, self.end_of(agent).as_ref()),
                    is_gap: request.is_gap,
                };
                self.ask_page(around, agent, number, next, false);
                return;
            }
            Ok((outcome, _)) => {
                self.complete(agent, number);
                if outcome == Outcome::Taken && !self.following.waiting.contains_key(agent) {
                    self.is_ready(agent);
                }
            }
        }
        self.has_ended(around, number);
    }

    /// The newest rows came, because too much was missing for all of it.
    pub(super) fn got_newest(
        &mut self,
        around: &mut Around<'_>,
        agent: &str,
        (number, request): (u64, Request),
        answer: Result<(Outcome, &Page), Failure>,
    ) {
        self.forced.remove(agent);
        if let Err(failure) = answer {
            return self.caught_up(around, agent, (number, request), Err(failure));
        }
        if self.following.owns(agent, number) {
            self.complete(agent, number);
            self.is_ready(agent);
        }
        self.has_ended(around, number);
    }

    fn complete(&mut self, agent: &str, number: u64) {
        let step = Step::Complete;
        self.following
            .catch_ups
            .insert(agent.into(), CatchUp { number, step });
    }

    fn has_ended(&mut self, around: &mut Around<'_>, number: u64) {
        // The daemon hears first what is wanted now.
        self.reconcile_if_due(around);
        self.following.in_flight.remove(&number);
        self.start_granted(around);
    }
}

/// Rows that came in the meantime are not asked for again, because they would show twice.
fn past(asked: Asked, end: Option<&Place>) -> Asked {
    match (asked, end) {
        (Asked::After(from), Some(end)) if end.epoch == from.epoch && end.seq > from.seq => {
            Asked::After(end.clone())
        }
        (asked, _) => asked,
    }
}
