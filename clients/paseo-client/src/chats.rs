//! The chats that the user opened, kept up to date.
//!
//! A chat that was opened once stays up to date until its tab closes, so that going back to it
//! needs no loading. The daemon tells what happens in these chats. What a chat missed, it asks for:
//! after it opens, after each connection, and whenever a number is missing.

mod asking;
mod following;

pub use following::Status;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use paseo_protocol::{
    AgentStreamEventPayload, AgentStreamMessagePayload, AgentTimelineItemPayload,
    AgentTimelineRewindMessagePayload, FetchAgentTimelineResponseMessagePayloadDirection,
    SessionOutboundMessage,
};

use crate::cache::Content;
use crate::chat::{
    Chat, Coverage, Live, LiveEvent, Page, PageContext, Place, Row, Running, Switched, Task, Time,
};
use crate::connection::{Connection, Effect, QuestionId, State};
use crate::directory::{Agent, Directory, OpenTurn, Turn, TurnNews};
use crate::prompts::Draft;
use crate::questions::Failure;
use crate::time::Moment;
use asking::{Asked, Fetch, For, Waiter};
use following::Following;

/// What a chat needs of the rest of the client.
pub struct Around<'a> {
    pub now: Moment,
    pub connection: &'a mut Connection,
    pub directory: &'a mut Directory,
}

/// What there is to see of one chat.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpenChat {
    pub chat: Chat,
    /// It had its first page. Until then the rows are only what happened since it opened.
    pub is_synced: bool,
    pub has_older: bool,
    /// Newer pages follow. Live events wait for them.
    pub has_newer: bool,
    pub older: Load,
    pub jump: Load,
    /// How many jumps came to their end, in one way or the other.
    pub ended_jumps: u64,
    /// The newest rows, which the user wants to go to while newer pages follow.
    pub newest: Load,
    /// How often asking for them came to its end, in one way or the other.
    pub ended_returns: u64,
    /// The turn that the rows belong to, if they can still miss its end. The agent can be done
    /// already.
    pub unsettled: Option<OpenTurn>,
    pub tasks: Vec<Task>,
    /// The prompts that are on their way to the daemon, by the ID that this client gave them.
    pub sending: Vec<String>,
    /// The number of the last time that messages were taken away. It is `None` if that never happened.
    pub rewound: Option<i64>,
    /// It took a page, which can be one without any use for it.
    had_page: bool,
    /// Which part of the chat came from the disk, until the first page. It goes on from there.
    kept: Option<Coverage>,
}

/// What an agent does right now, for the interface.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    pub is_working: bool,
    /// The user asked it to stop.
    pub is_stopping: bool,
    /// The turn that runs, if it is known.
    pub turn: Option<OpenTurn>,
}

impl Activity {
    /// An agent also works while a prompt is on its way to it.
    pub fn of(agent: Option<&Agent>, open: Option<&OpenChat>) -> Self {
        let turn = agent.map(|agent| &agent.turn);
        let is_sending = open.is_some_and(|open| !open.sending.is_empty());
        Self {
            is_working: is_sending || !matches!(turn, None | Some(Turn::Idle { .. })),
            is_stopping: agent.is_some_and(|agent| agent.stopping.is_some()),
            turn: match turn {
                Some(Turn::Open(turn)) => Some(turn.clone()),
                _ => None,
            },
        }
    }

    /// The same for the rows of its chat, which may still miss the end of a turn that is over.
    #[must_use]
    pub fn in_chat(self, open: Option<&OpenChat>) -> Self {
        match open.and_then(|open| open.unsettled.as_ref()) {
            Some(turn) if !self.is_working => Self {
                is_working: true,
                is_stopping: false,
                turn: Some(turn.clone()),
            },
            _ => self,
        }
    }
}

/// How far something is that the user asked for.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Load {
    #[default]
    Idle,
    Loading,
    Failed(Failure),
}

/// All chats that are there or wanted, at one moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown(BTreeMap<String, ShownChat>);

#[derive(Debug, Clone, PartialEq)]
pub struct ShownChat {
    pub status: Status,
    /// `None` if nothing of it is there yet.
    pub open: Option<Arc<OpenChat>>,
}

impl FromIterator<(String, ShownChat)> for Shown {
    fn from_iter<I: IntoIterator<Item = (String, ShownChat)>>(chats: I) -> Self {
        Self(chats.into_iter().collect())
    }
}

impl Shown {
    /// `None` for a chat that was not opened.
    pub fn get(&self, agent: &str) -> Option<&ShownChat> {
        self.0.get(agent)
    }
}

/// Hand every effect of the connection to [`Chats::hear`], after the directory had it.
#[derive(Default)]
pub struct Chats {
    open: BTreeMap<String, Arc<OpenChat>>,
    /// The last rewind of each chat. A page from before it still has what is gone.
    rewinds: HashMap<String, Place>,
    following: Following,
    fetches: Vec<Fetch>,
    /// Chats whose first page was asked for.
    loading: HashMap<String, FirstPage>,
    /// Chats whose next newest page replaces what is there.
    forced: HashSet<String>,
    jumps: u64,
    reloads: u64,
    /// The end of each of them that nobody took yet.
    reloaded: Vec<(u64, Result<(), Failure>)>,
    has_changed: bool,
    /// The chats that changed since they were last kept on the disk.
    unkept: HashSet<String>,
}

/// What was asked for first in a chat without a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FirstPage {
    Newest,
    /// What came after the rows that were kept on the disk.
    After,
}

/// What came of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Taken,
    /// It is from before a rewind.
    Stale,
    /// Nobody shows this archived chat any more.
    Unwanted,
    /// More follows than it is worth to ask for page by page.
    Overflows,
}

impl Chats {
    /// `None` if nothing of it is there yet.
    pub fn get(&self, agent: &str) -> Option<&Arc<OpenChat>> {
        self.open.get(agent)
    }

    pub fn shown(&self, connection: &Connection) -> Shown {
        let agents = self.open.keys().chain(self.following.desired());
        let chats = agents.map(|agent| {
            let chat = ShownChat {
                status: self.status(connection, agent),
                open: self.open.get(agent).cloned(),
            };
            (agent.clone(), chat)
        });
        Shown(chats.collect())
    }

    /// Whether anything is different since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.has_changed)
    }

    /// Asks for older rows, unless there are none or that runs already.
    pub fn load_older(&mut self, around: &mut Around<'_>, agent: &str) -> bool {
        if around.connection.state() != &State::Connected {
            return false;
        }
        let Some(open) = self
            .open
            .get(agent)
            .filter(|one| one.is_synced && one.has_older && one.older != Load::Loading)
        else {
            return false;
        };
        let Some(own) = &open.chat.coverage else {
            return false;
        };
        let start = Place {
            epoch: own.epoch.clone(),
            seq: own.start,
        };
        self.change(agent).older = Load::Loading;
        self.fetch(around, agent, Asked::Before(start), For::Older);
        true
    }

    /// Asks for the rows around an old prompt, which can leave a gap after them.
    pub fn jump(&mut self, around: &mut Around<'_>, agent: &str, to: Place) {
        self.change(agent).jump = Load::Loading;
        self.jumps += 1;
        let jump = For::Jump(self.jumps);
        self.fetch(around, agent, Asked::Around(to), jump);
    }

    /// Asks for the newest rows, which take the place of the pages in between.
    pub fn return_to_end(&mut self, around: &mut Around<'_>, agent: &str) {
        self.change(agent).newest = Load::Loading;
        self.fetch(around, agent, Asked::Tail, For::Return);
    }

    /// Asks for the newest rows after the daemon loaded the agent again. It answers with nothing but the end of the chat
    /// that is there, unless that has become another one. [`take_reloaded`](Self::take_reloaded) tells the end by this
    /// number.
    pub fn reload(&mut self, around: &mut Around<'_>, agent: &str) -> u64 {
        self.reloads += 1;
        let known = self.open.get(agent).filter(|open| open.is_synced);
        let known = known.and_then(|open| open.chat.coverage.as_ref());
        let asked = known.map_or(Asked::Tail, |own| {
            Asked::TailSince(Place {
                epoch: own.epoch.clone(),
                seq: own.end,
            })
        });
        self.fetch(around, agent, asked, For::Reload(self.reloads));
        self.reloads
    }

    pub fn take_reloaded(&mut self) -> Vec<(u64, Result<(), Failure>)> {
        std::mem::take(&mut self.reloaded)
    }

    /// Shows what the user sends, before the daemon has it. `id` is the client's name for it.
    pub fn send(&mut self, around: &Around<'_>, agent: &str, id: &str, draft: &Draft) {
        let time = Time::from(around.now.wall);
        let known = around.directory.shown().agents.get(agent);
        let switch = draft.switch.as_ref().zip(known);
        let switch = switch.filter(|(to, from)| to.provider != from.said.provider);
        let switch = switch.map(|(to, from)| {
            let switched = Switched::Asked {
                from_provider: from.said.provider.clone(),
                to_provider: to.provider.clone(),
                from_model: from.said.model.clone(),
                to_model: to.model.clone(),
            };
            Row::asked_switch(id, switched, time)
        });
        // Daemons before 0.2.6 do not surely tell of it again.
        let server = around.connection.server();
        let is_told = server.is_some_and(|server| server.can("canonicalSubmittedPrompts"));
        let open = self.change(agent);
        open.chat.rows.send(Row::sent(id, draft, time), switch);
        if is_told {
            open.sending.push(id.into());
        }
    }

    /// Takes back what could not be sent.
    pub fn unsend(&mut self, agent: &str, id: &str) {
        let open = self.change(agent);
        open.chat.rows.unsend(id);
        open.sending.retain(|own| own != id);
    }

    /// What has to be kept on the disk since the last call.
    pub fn take_unkept(&mut self, directory: &Directory) -> Vec<(String, Content)> {
        let unkept = std::mem::take(&mut self.unkept).into_iter();
        let contents = unkept.filter_map(|agent| {
            let open = self.open.get(&agent)?;
            if !open.is_synced && open.chat.rows.settled.is_empty() {
                return None;
            }
            let unsettled = match directory.turn(&agent) {
                Some(Turn::Open(turn)) => Some(turn.clone()),
                _ => open.unsettled.clone(),
            };
            let open = open.clone();
            Some((agent, Content::Chat { open, unsettled }))
        });
        contents.collect()
    }

    /// Takes what is for the chats, and gives back everything else.
    pub fn hear(&mut self, around: &mut Around<'_>, effect: Effect) -> Option<Effect> {
        let left = self.take(around, effect);
        self.reconcile_if_due(around);
        left
    }

    fn take(&mut self, around: &mut Around<'_>, effect: Effect) -> Option<Effect> {
        match effect {
            Effect::Interrupted => {
                self.set_connected(around, false);
                Some(effect)
            }
            Effect::State(State::Connected) => {
                self.set_connected(around, true);
                Some(effect)
            }
            Effect::State(_) => {
                self.set_connected(around, false);
                Some(effect)
            }
            Effect::Snapshot(id, message) if self.is_watch(id) => {
                if let SessionOutboundMessage::AgentTimelineSetSubscriptionResponse(answer) =
                    &*message
                {
                    self.watched(around, id, Ok(&answer.payload));
                }
                None
            }
            Effect::Refused(id, failure) if self.is_watch(id) => {
                self.watched(around, id, Err(failure));
                None
            }
            Effect::Update(id, message) if self.is_watch(id) => {
                self.update(around, &message);
                None
            }
            Effect::Answer(id, answer) => self.answered(around, id, answer),
            other => Some(other),
        }
    }

    /// Call this whenever the directory changed.
    pub fn follow_directory(&mut self, around: &mut Around<'_>) {
        // The original forgets here that the first page is on its way. That page then goes on top
        // of the rows that came before it, in place of replacing them.
        for agent in around.directory.take_gone() {
            self.loading.remove(&agent);
        }
        self.publish(around);
        self.release_unwanted(around.directory);
        self.reconcile_if_due(around);
    }

    fn change(&mut self, agent: &str) -> &mut OpenChat {
        self.has_changed = true;
        Arc::make_mut(self.open.entry(agent.into()).or_default())
    }

    /// Chats stay while they are hidden. One of an archived agent only stays while it is shown.
    fn is_wanted(&self, directory: &Directory, agent: &str) -> bool {
        self.following.is_visible(agent) || !directory.is_archived(agent)
    }

    fn release_unwanted(&mut self, directory: &Directory) {
        let own = std::mem::take(&mut self.open);
        let count = own.len();
        self.open = own
            .into_iter()
            .filter(|(agent, open)| self.is_wanted(directory, agent) || !open.has_history())
            .collect();
        self.has_changed |= self.open.len() != count;
    }

    fn update(&mut self, around: &mut Around<'_>, message: &SessionOutboundMessage) {
        match message {
            SessionOutboundMessage::AgentStream(told) => self.told(around, &told.payload),
            SessionOutboundMessage::AgentTimelineRewind(told) => {
                self.rewound(around, &told.payload)
            }
            SessionOutboundMessage::AgentTimelineReplacement(told) => {
                let agent = &told.payload.agent_id;
                self.fetch(around, agent, Asked::Tail, For::Replacement);
            }
            _ => {}
        }
    }

    fn told(&mut self, around: &mut Around<'_>, told: &AgentStreamMessagePayload) {
        let agent = &told.agent_id;
        let place = told.epoch.as_deref().zip(told.seq);
        let live = Live {
            event: LiveEvent::Agent(told.event.clone()),
            place: place.map(|(epoch, seq)| Place {
                epoch: epoch.into(),
                seq,
            }),
            time: Time::parse(&told.timestamp).unwrap_or_default(),
        };
        self.live(around, agent, &live);
        if self.is_wanted(around.directory, agent)
            && let Some(news) = turn_news(&told.event, live.time)
        {
            around.directory.hear_turn(agent, news);
        }
    }

    fn rewound(&mut self, around: &mut Around<'_>, told: &AgentTimelineRewindMessagePayload) {
        let place = Place {
            epoch: told.epoch.as_str().into(),
            seq: told.seq,
        };
        if self.is_wanted(around.directory, &told.agent_id) {
            self.note_rewind(&told.agent_id, &place);
        }
        let live = Live {
            event: LiveEvent::Rewind {
                from: told.retire_from_seq,
            },
            place: Some(place),
            time: Time::default(),
        };
        self.live(around, &told.agent_id, &live);
        self.show_rewind(&told.agent_id);
    }

    fn show_rewind(&mut self, agent: &str) {
        let Some(open) = self.open.get(agent) else {
            return;
        };
        let epoch = open.chat.coverage.as_ref().map(|own| &own.epoch);
        let last = self.rewinds.get(agent);
        let last = last.filter(|last| Some(&last.epoch) == epoch);
        let last = last.map(|last| last.seq);
        if open.rewound != last {
            self.change(agent).rewound = last;
        }
    }

    fn live(&mut self, around: &mut Around<'_>, agent: &str, live: &Live) {
        let waits = self
            .open
            .get(agent)
            .is_some_and(|one| one.is_synced && one.has_newer);
        if waits || !self.is_wanted(around.directory, agent) {
            return;
        }
        self.unkept.insert(agent.into());
        let open = self.change(agent);
        let heard = open.chat.hear(live, open.is_synced);
        open.sending.retain(|id| !heard.confirmed.contains(id));
        if let Some(tasks) = heard.tasks {
            open.tasks = tasks;
        }
        if let Some(place) = heard.missing_after {
            self.recover(around, agent, place);
        }
    }

    fn note_rewind(&mut self, agent: &str, place: &Place) {
        let known = self.rewinds.get(agent);
        if known.is_none_or(|known| known.epoch != place.epoch || known.seq < place.seq) {
            self.rewinds.insert(agent.into(), place.clone());
        }
    }

    /// Asks for a page, or waits for the same one if it is on its way.
    fn fetch(&mut self, around: &mut Around<'_>, agent: &str, asked: Asked, reason: For) {
        self.fetch_for(around, agent, asked, reason, 1);
    }

    fn fetch_for(
        &mut self,
        around: &mut Around<'_>,
        agent: &str,
        asked: Asked,
        reason: For,
        attempt: u32,
    ) {
        let waiter = Waiter {
            reason,
            version: around.directory.version(agent),
            attempt,
        };
        let mut running = self.fetches.iter_mut();
        if let Some(same) = running.find(|one| one.agent == agent && one.asked == asked) {
            same.waiters.push(waiter);
            return;
        }
        let server = around.connection.server();
        let whole_turns = server.is_some_and(|server| server.can("wholeTurnTimeline"));
        let question = asked.question(agent, whole_turns);
        self.fetches.push(Fetch {
            question: around.connection.ask(around.now, question),
            agent: agent.into(),
            asked,
            waiters: vec![waiter],
        });
    }

    fn answered(
        &mut self,
        around: &mut Around<'_>,
        id: QuestionId,
        answer: Result<Arc<SessionOutboundMessage>, Failure>,
    ) -> Option<Effect> {
        let Some(index) = self.fetches.iter().position(|one| one.question == id) else {
            return Some(Effect::Answer(id, answer));
        };
        let fetch = self.fetches.remove(index);
        let agent = &*fetch.agent;
        let page = match &answer {
            Ok(message) => match &**message {
                SessionOutboundMessage::FetchAgentTimelineResponse(answer) => {
                    match answer.payload.error.as_ref().filter(|why| !why.is_empty()) {
                        Some(why) => Err(Failure::Refused {
                            error: why.clone(),
                            code: None,
                            request: None,
                            in_answer: true,
                        }),
                        None => Ok(&answer.payload),
                    }
                }
                _ => Err(Failure::Broken("fetch_agent_timeline_response".into())),
            },
            Err(failure) => Err(failure.clone()),
        };
        // All of them take the page before any of them asks for more.
        let mut heard = vec![];
        for waiter in fetch.waiters {
            let taken = page.clone().map(|page| {
                if let Some(said) = &page.agent {
                    around.directory.take_agent(waiter.version, said);
                    // It can be archived, and then nobody needs the page.
                    self.publish(around);
                    self.release_unwanted(around.directory);
                }
                let reason = &waiter.reason;
                let may_overflow = matches!(
                    reason,
                    For::CatchUp {
                        may_overflow: true,
                        ..
                    }
                );
                (self.take_page(around, page, may_overflow), page)
            });
            heard.push((waiter, taken));
        }
        for (waiter, taken) in heard {
            let taken = match taken {
                Ok((Outcome::Stale, _)) if waiter.attempt < asking::ATTEMPTS => {
                    let (reason, attempt) = (waiter.reason, waiter.attempt + 1);
                    self.fetch_for(around, agent, fetch.asked.clone(), reason, attempt);
                    continue;
                }
                Ok((Outcome::Stale, _)) => Err(Failure::Rewound(agent.into())),
                taken => taken,
            };
            self.finish(around, agent, waiter.reason, taken);
        }
        None
    }

    fn finish(
        &mut self,
        around: &mut Around<'_>,
        agent: &str,
        reason: For,
        answer: Result<(Outcome, &Page), Failure>,
    ) {
        let load = || match &answer {
            Ok(_) => Load::Idle,
            Err(failure) => Load::Failed(failure.clone()),
        };
        match reason {
            For::CatchUp {
                number,
                request,
                is_first,
                ..
            } => {
                if is_first && answer.is_err() {
                    self.loading.remove(agent);
                }
                self.caught_up(around, agent, (number, request), answer);
            }
            For::Newest { number, request } => {
                self.got_newest(around, agent, (number, request), answer);
            }
            For::Older if self.open.contains_key(agent) => self.change(agent).older = load(),
            For::Jump(jump) if jump == self.jumps && self.open.contains_key(agent) => {
                let open = self.change(agent);
                open.jump = load();
                open.ended_jumps += 1;
            }
            For::Return if self.open.contains_key(agent) => {
                let open = self.change(agent);
                open.newest = load();
                open.ended_returns += 1;
            }
            For::Reload(number) => self.reloaded.push((number, answer.map(|_| ()))),
            For::Replacement | For::Older | For::Jump(_) | For::Return => {}
        }
    }

    /// With `may_overflow`, a page that is not the last one is left out.
    fn take_page(&mut self, around: &mut Around<'_>, page: &Page, may_overflow: bool) -> Outcome {
        use FetchAgentTimelineResponseMessagePayloadDirection as Direction;

        let agent = &*page.agent_id;
        if !self.is_wanted(around.directory, agent) {
            return Outcome::Unwanted;
        }
        let is_before = |known: &Place| {
            page.direction != Direction::After
                && *known.epoch == *page.epoch
                && page.window.max_seq < known.seq
        };
        if self.rewinds.get(agent).is_some_and(is_before) {
            return Outcome::Stale;
        }
        for gone in page.retirements.iter().flatten() {
            let place = Place {
                epoch: page.epoch.as_str().into(),
                seq: gone.seq,
            };
            self.note_rewind(agent, &place);
        }
        let is_forward = page.direction == Direction::After;
        if may_overflow && is_forward && page.has_newer && page.end_cursor.is_some() {
            return Outcome::Overflows;
        }
        let is_forced = page.direction == Direction::Tail && self.forced.remove(agent);
        let forced = is_forced.then(|| Page {
            reset: true,
            ..page.clone()
        });
        let missing = self.apply(around.directory, forced.as_ref().unwrap_or(page));
        self.show_rewind(agent);
        if let Some(place) = missing {
            self.recover(around, agent, place);
        }
        Outcome::Taken
    }

    /// Gives the place after which rows are still missing.
    fn apply(&mut self, directory: &Directory, page: &Page) -> Option<Place> {
        use FetchAgentTimelineResponseMessagePayloadDirection as Direction;

        let agent = &*page.agent_id;
        let turn = directory.turn(agent);
        let turn = turn.filter(|_| !directory.waits_for_permission(agent));
        let running = match turn {
            Some(Turn::Open(OpenTurn { id: Some(id), .. })) => Running::Turn(id),
            Some(Turn::Open(OpenTurn { id: None, .. })) => Running::Unnamed,
            _ => Running::None,
        };
        let is_idle = matches!(directory.turn(agent), Some(Turn::Idle { .. }));
        // Pages that go back say nothing about the end of the chat.
        let is_older = page.direction == Direction::Before;
        let is_forward = page.direction == Direction::After;
        let is_current = page.direction == Direction::Tail || !is_older && !page.has_newer;

        let is_reload = self.loading.contains_key(agent);
        if page.error.is_none() {
            self.unkept.insert(agent.into());
        }
        let open = self.change(agent);
        if !open.is_synced {
            open.chat.coverage.clone_from(&open.kept);
        }
        let sending = std::mem::take(&mut open.sending);
        let context = PageContext {
            is_reload,
            sending: &sending,
            running,
        };
        let taken = open.chat.take(page, context);
        open.had_page = true;
        open.sending = sending;
        open.sending.retain(|id| !taken.confirmed.contains(id));
        if is_current && is_idle && taken.missing_after.is_none() {
            open.settle_ended_turn(page);
        }
        if let Some(has_older) = taken.has_older {
            open.has_older = has_older;
        }
        if !is_older {
            open.has_newer = page.has_newer;
        }
        if !taken.is_known {
            open.tasks = open.chat.rows.last_tasks();
        }
        if is_current {
            open.is_synced = true;
            open.kept = None;
            open.unsettled = None;
        }
        let is_first = match self.loading.get(agent) {
            Some(FirstPage::Newest) => page.direction == Direction::Tail,
            Some(FirstPage::After) => is_forward,
            None => false,
        };
        if (is_first || page.reset) && !(is_forward && page.has_newer) {
            self.loading.remove(agent);
        }
        taken.missing_after
    }
}

impl OpenChat {
    /// Without any, the original does not notice that there is something to release.
    fn has_history(&self) -> bool {
        let Chat { rows, coverage, .. } = &self.chat;
        self.had_page || coverage.is_some() || !(rows.settled.is_empty() && rows.live.is_empty())
    }

    /// The end of a turn is not a row, so it can be lost with the connection. If the page has all
    /// of the live rows, they are done.
    fn settle_ended_turn(&mut self, page: &Page) {
        let Some(turn) = &self.unsettled else {
            return;
        };
        let is_covered = |row: &Arc<Row>| {
            let at = row.position.as_ref();
            row.turn == turn.id
                && at.is_some_and(|at| *at.epoch == *page.epoch && at.seq <= page.window.max_seq)
        };
        if self.chat.rows.live.iter().all(is_covered) {
            self.chat.rows.settle();
        }
    }
}

fn turn_news(event: &AgentStreamEventPayload, time: Time) -> Option<TurnNews> {
    use AgentStreamEventPayload as Event;

    let opened = |id: Option<&String>, by_prompt| TurnNews::Opened {
        turn: OpenTurn {
            id: id.cloned(),
            started: Some(time),
        },
        by_prompt,
    };
    let closed = |id: Option<&String>, next_follows: Option<bool>| TurnNews::Closed {
        id: id.cloned(),
        next_follows: next_follows == Some(true),
    };
    match event {
        Event::TurnStarted(own) => Some(opened(own.turn_id.as_ref(), false)),
        Event::Timeline(own) if matches!(own.item, AgentTimelineItemPayload::UserMessage(_)) => {
            let id = own.turn_id.as_ref().filter(|id| !id.is_empty());
            id.map(|id| opened(Some(id), true))
        }
        Event::TurnCompleted(own) => Some(closed(own.turn_id.as_ref(), own.next_turn_pending)),
        Event::TurnCanceled(own) => Some(closed(own.turn_id.as_ref(), own.next_turn_pending)),
        Event::TurnFailed(own) => Some(closed(own.turn_id.as_ref(), None)),
        _ => None,
    }
}
