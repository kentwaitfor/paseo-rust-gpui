//! Agents that follow others: who waits for whom, and when a follower hears about an agent.
//!
//! An agent is only done when nothing goes on that would wake it again: no turn, no background
//! work, no message that waits, and no agent that it follows itself. Two agents can follow each
//! other, so the search for such work never goes back to an agent that it came from.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::letters::Sender;
use super::news::{End, News, What};
use super::reported::Reported;
use super::{Request, Status};

/// One agent follows another one until either of them is gone, or it is told to stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Following {
    pub id: String,
    pub follower: String,
    pub followed: String,
    /// The follower made the other agent. It ends when that one gets another parent.
    pub by_birth: bool,
    /// The last turn that the follower knows about.
    pub last: Option<String>,
    pub since: String,
}

/// What can be seen of the agents.
pub trait Sight {
    /// `None` if there is no such agent.
    fn view(&self, agent: &str) -> Option<View>;

    /// Whether the agent has work of its own: a turn, background work, a question that is open or
    /// a message that waits. Work that comes only from news about the agents in `except` is none.
    fn works(&self, agent: &str, except: &BTreeSet<&str>) -> bool;

    /// Whether the turn came only from news about the agent `from`.
    fn came_from(&self, agent: &str, turn: &str, from: &str) -> bool;
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub title: Option<String>,
    pub status: Status,
    pub archived: bool,
    pub last_turn: Option<String>,
    /// The last thing that the agent said.
    pub answer: Option<String>,
    pub error: Option<String>,
    pub requests: Vec<Request>,
    pub updated_at: String,
}

/// Something that happens to an agent.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Started,
    /// Its status, its background work or what it waits for is not as before.
    Changed,
    Tool {
        call: String,
        name: String,
        running: bool,
    },
    Asked(Box<Request>),
    /// The request with this id has its answer.
    Answered(String),
    Ended(Ending),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ending {
    pub how: How,
    pub turn: Option<String>,
    pub answer: Option<String>,
    /// Another turn follows at once.
    pub next_turn: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum How {
    #[default]
    Completed,
    Failed(String),
    Canceled,
}

/// What the daemon has to do now, in this order.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// The follower knows about this turn.
    Note {
        id: String,
        last: String,
    },
    Forget {
        id: String,
    },
    Tell(Notice),
    /// The agent waits for this many others now.
    Waits {
        agent: String,
        count: usize,
    },
}

/// A message to a follower.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    /// Always the same one for the same news, so that it cannot arrive twice.
    pub id: String,
    pub to: String,
    pub about: String,
    pub title: String,
    pub what: Happened,
    pub answer: Option<String>,
    /// Call [`Follows::told`] with this id once the follower's provider has the message.
    pub following: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Happened {
    Finished,
    Failed(Option<String>),
    Canceled(Option<String>),
    Asks(Box<Request>),
    Gone(End),
    /// The message with this id never arrived.
    Missed(End, String),
}

impl Notice {
    /// `server` is the daemon that has the agent.
    pub fn news<'a>(&'a self, server: &'a str) -> News<'a> {
        News {
            agent: &self.about,
            server,
            title: &self.title,
            what: match &self.what {
                Happened::Finished => What::Finished,
                Happened::Failed(error) => What::Failed(error.as_deref()),
                Happened::Canceled(error) => What::Canceled(error.as_deref()),
                Happened::Asks(request) => What::Asks(request),
                Happened::Gone(end) => What::Gone(*end),
                Happened::Missed(end, message) => What::Missed(*end, message),
            },
            answer: self.answer.as_deref(),
        }
    }
}

/// An agent that was archived or deleted.
#[derive(Debug, Clone, Copy)]
pub struct Gone<'a> {
    pub agent: &'a str,
    pub title: Option<&'a str>,
    pub end: End,
    /// The agent that did it, if it was one.
    pub by: Option<&'a str>,
}

/// What the follower knows about the other agent when it begins to follow.
#[derive(Debug, Clone, Copy, Default)]
pub struct Beginning {
    /// The other agent has work.
    pub active: bool,
    /// Its first turn is still to come.
    pub first: bool,
}

#[derive(Debug)]
struct Tie {
    of: Following,
    reported: Reported,
    /// The other agent did something since the last news.
    active: bool,
    first: bool,
    /// The end of a turn that is not told yet, because the agent still waits for something.
    turn: Option<String>,
    answer: Option<String>,
    asked: BTreeSet<String>,
    queue: VecDeque<Queued>,
    recheck: bool,
    telling: Option<Telling>,
}

#[derive(Debug)]
enum Queued {
    Active,
    Changed {
        answer: Option<String>,
        told: bool,
    },
    Asked(Vec<Request>, Option<String>),
    Ended {
        ending: Ending,
        told: bool,
        first: bool,
    },
}

/// What is on its way to the follower.
#[derive(Debug)]
enum Telling {
    /// The end of this turn.
    End { turn: String, finished: bool },
    /// The first of these questions.
    Questions(VecDeque<Request>, Option<String>),
}

/// Everything that agents of this daemon follow.
#[derive(Debug, Default)]
pub struct Follows {
    ties: Vec<Tie>,
    /// Agents that are being archived. The end of their turns is no news.
    leaving: BTreeSet<String>,
    counts: BTreeMap<String, usize>,
    steps: Vec<Step>,
}

impl Follows {
    /// What to do after the last calls.
    #[must_use = "the daemon has to do these"]
    pub fn steps(&mut self) -> Vec<Step> {
        std::mem::take(&mut self.steps)
    }

    pub fn is_following(&self, follower: &str, followed: &str) -> bool {
        self.find(follower, followed).is_some()
    }

    /// What the agent follows, in the order in which it began.
    pub fn all_of(&self, follower: &str) -> Vec<&Following> {
        let mut all: Vec<_> = self.from(follower).map(|tie| &tie.of).collect();
        all.sort_by(|a, b| (&a.since, &a.id).cmp(&(&b.since, &b.id)));
        all
    }

    /// The agent that a notice with this id is about, while its follower still follows it.
    pub fn about(&self, notice: &str) -> Option<&str> {
        let (id, _) = notice.split_once(':')?;
        let tie = self.ties.iter().find(|tie| tie.of.id == id)?;
        Some(&tie.of.followed)
    }

    /// How many agents this one waits for.
    pub fn waits_for(&self, agent: &str) -> usize {
        self.counts.get(agent).copied().unwrap_or(0)
    }

    /// Whether news may still come to the agent.
    pub fn expects_news(&self, agent: &str) -> bool {
        self.waits_for(agent) > 0
            || self
                .from(agent)
                .any(|tie| tie.telling.is_some() || !tie.queue.is_empty())
    }

    pub fn follow(&mut self, sight: &impl Sight, following: Following, beginning: Beginning) {
        let Beginning { active, first } = beginning;
        if let Some(index) = self.find(&following.follower, &following.followed) {
            let tie = &mut self.ties[index];
            tie.of = following;
            tie.active |= active;
            tie.first |= first;
            return self.run(sight);
        }
        let now = self.look(sight, &following.followed);
        self.ties.push(Tie {
            of: following,
            reported: Reported::default(),
            active,
            first,
            turn: None,
            answer: None,
            asked: BTreeSet::new(),
            queue: VecDeque::from([now]),
            recheck: false,
            telling: None,
        });
        self.run(sight);
    }

    /// Goes on after a start of the daemon.
    pub fn restore(&mut self, sight: &impl Sight, following: Following) {
        if !is_here(sight, &following.follower) {
            return self.steps.push(Step::Forget { id: following.id });
        }
        let view = sight.view(&following.followed);
        let Some(view) = view.as_ref().filter(|view| !view.archived) else {
            let end = view.as_ref().map_or(End::Deleted, |_| End::Archived);
            let id = following.id;
            if following.last.is_none() {
                self.steps.push(Step::Tell(Notice {
                    id: gone_id(&id, end, true),
                    to: following.follower,
                    title: title(view.as_ref(), &following.followed),
                    about: following.followed,
                    what: Happened::Gone(end),
                    answer: None,
                    following: None,
                }));
            }
            return self.steps.push(Step::Forget { id });
        };
        let except = BTreeSet::from([&*following.follower]);
        let active = sight.works(&following.followed, &except)
            || (view.last_turn.is_some() && view.last_turn != following.last)
            || (following.last.is_none() && view.status == Status::Error);
        let beginning = Beginning {
            active,
            first: false,
        };
        self.follow(sight, following, beginning);
    }

    /// `false` if the agent did not follow the other one.
    pub fn unfollow(&mut self, sight: &impl Sight, follower: &str, followed: &str) -> bool {
        let found = self.find(follower, followed);
        if let Some(index) = found {
            self.forget(index);
            self.run(sight);
        }
        found.is_some()
    }

    /// The agent has another parent now, or none.
    pub fn detached(&mut self, sight: &impl Sight, agent: &str) {
        self.forget_all(|of| of.by_birth && of.followed == agent);
        self.run(sight);
    }

    pub fn happened(&mut self, sight: &impl Sight, agent: &str, event: Event) {
        if let Event::Tool {
            call,
            name,
            running,
        } = event
        {
            for tie in self.to(agent) {
                tie.reported.uses_tool(&call, &name, running);
            }
            return;
        }
        self.wakes(sight, agent);
        let answer = match event {
            Event::Changed | Event::Asked(_) if self.is_followed(agent) => {
                sight.view(agent).and_then(|view| view.answer)
            }
            _ => None,
        };
        for tie in self.to(agent) {
            tie.hears(event.clone(), answer.clone());
        }
        self.run(sight);
    }

    /// A message came for the agent.
    pub fn got_message(&mut self, sight: &impl Sight, agent: &str, sender: Option<&Sender>) {
        if let Some(Sender::Agent(from)) = sender
            && let Some(index) = self.find(agent, &from.agent)
        {
            self.ties[index].reported.wrote();
        }
        let news_from = match sender {
            Some(Sender::Notice(from, _)) => Some(&from.agent),
            _ => None,
        };
        for tie in self.to(agent) {
            tie.active |= news_from != Some(&tie.of.follower);
        }
        self.run(sight);
    }

    /// The messages that wait for the agent are not as before.
    pub fn queue_changed(&mut self, sight: &impl Sight, agent: &str) {
        self.to(agent).for_each(|tie| tie.recheck = true);
        self.run(sight);
    }

    /// The agent is about to be archived or deleted. See [`Self::gone`] and [`Self::stays`].
    pub fn leaves(&mut self, agent: &str) {
        self.leaving.insert(agent.into());
    }

    pub fn stays(&mut self, sight: &impl Sight, agent: &str) {
        self.leaving.remove(agent);
        self.queue_changed(sight, agent);
    }

    /// The agent was archived or deleted. `worked` says whether it was in the middle of something.
    /// The agents in `writers` wrote to it and hear in another way that it is gone.
    pub fn gone(&mut self, sight: &impl Sight, gone: Gone, worked: bool, writers: &[&str]) {
        self.leaving.remove(gone.agent);
        self.forget_all(|of| of.follower == gone.agent);
        for of in self.forget_all(|of| of.followed == gone.agent) {
            let knows = gone.by == Some(&of.follower) || writers.contains(&&*of.follower);
            if worked && !knows && is_here(sight, &of.follower) {
                self.steps.push(Step::Tell(Notice {
                    id: gone_id(&of.id, gone.end, false),
                    to: of.follower,
                    about: gone.agent.into(),
                    title: gone.title(sight),
                    what: Happened::Gone(gone.end),
                    answer: None,
                    following: None,
                }));
            }
        }
        self.run(sight);
    }

    /// The agent is gone, and never got this message.
    pub fn missed(&mut self, sight: &impl Sight, gone: Gone, message: &str, sender: &Sender) {
        let Sender::Agent(from) = sender else { return };
        // The daemon that has the sender tells it.
        if from.server.is_some() || gone.by == Some(&from.agent) || !is_here(sight, &from.agent) {
            return;
        }
        self.steps.push(Step::Tell(Notice {
            id: format!("undelivered:{}:{message}", gone.agent),
            to: from.agent.clone(),
            about: gone.agent.into(),
            title: gone.title(sight),
            what: Happened::Missed(gone.end, message.into()),
            answer: None,
            following: None,
        }));
    }

    /// The follower's provider has the notice, or the user took it back.
    pub fn told(&mut self, sight: &impl Sight, id: &str) {
        let Some(index) = self.ties.iter().position(|tie| tie.of.id == id) else {
            return;
        };
        match self.ties[index].telling.take() {
            Some(Telling::End { turn, finished }) => {
                self.note(index, turn);
                let settled = self.is_settled(sight, &self.ties[index]);
                let tie = &mut self.ties[index];
                tie.first = false;
                tie.active = !settled;
                if finished {
                    tie.turn = None;
                    tie.answer = None;
                }
            }
            Some(Telling::Questions(mut questions, answer)) => {
                if let Some(question) = questions.pop_front() {
                    self.ties[index].asked.insert(question.id);
                }
                self.ask(sight, index, questions, answer);
            }
            None => {}
        }
        self.run(sight);
    }

    /// Notes that an agent has work, before anything else is decided about it.
    fn wakes(&mut self, sight: &impl Sight, agent: &str) {
        for tie in self.to(agent) {
            if sight.works(agent, &BTreeSet::from([&*tie.of.follower])) {
                tie.active = true;
                tie.first = false;
            }
        }
    }

    /// Handles what is queued, as far as nothing is on its way to the follower.
    fn run(&mut self, sight: &impl Sight) {
        loop {
            let mut index = 0;
            while index < self.ties.len() {
                let tie = &mut self.ties[index];
                if tie.telling.is_some() {
                    index += 1;
                    continue;
                }
                let next = if std::mem::take(&mut tie.recheck) {
                    None
                } else if let Some(next) = tie.queue.pop_front() {
                    Some(next)
                } else {
                    index += 1;
                    continue;
                };
                if !is_here(sight, &self.ties[index].of.follower) {
                    self.forget(index);
                } else if !self.leaving.contains(&self.ties[index].of.followed) {
                    self.handle(sight, index, next);
                }
            }
            if !self.count(sight) {
                return;
            }
        }
    }

    /// Counts again who waits for whom. `true` if that changes what is left to do.
    fn count(&mut self, sight: &impl Sight) -> bool {
        let mut agents: BTreeSet<String> = self.counts.keys().cloned().collect();
        agents.extend(self.ties.iter().map(|tie| tie.of.follower.clone()));
        let mut again = false;
        for agent in agents {
            let visited = BTreeSet::from([&*agent]);
            let awaited = self.from(&agent);
            let count = awaited
                .filter(|tie| self.reaches_work(sight, tie, &visited))
                .count();
            if count == self.waits_for(&agent) {
                continue;
            }
            if count == 0 {
                self.counts.remove(&agent);
            } else {
                self.counts.insert(agent.clone(), count);
            }
            let answer = self.is_followed(&agent).then(|| sight.view(&agent));
            let answer = answer.flatten().and_then(|view| view.answer);
            for tie in self.to(&agent) {
                tie.recheck |= count == 0;
                tie.hears(Event::Changed, answer.clone());
                again = true;
            }
            self.steps.push(Step::Waits { agent, count });
        }
        again
    }

    /// Whether the followed agent does something, or waits for one that does. Agents in `visited`
    /// don't count, because the search came from them.
    fn reaches_work(&self, sight: &impl Sight, tie: &Tie, visited: &BTreeSet<&str>) -> bool {
        let agent = &*tie.of.followed;
        if tie.first {
            return true;
        }
        if visited.contains(agent) {
            return false;
        }
        if tie.telling.is_some() || sight.works(agent, visited) {
            return true;
        }
        let mut visited = visited.clone();
        visited.insert(agent);
        self.from(agent)
            .any(|next| self.reaches_work(sight, next, &visited))
    }

    /// Whether the followed agent is done, apart from what it does for the follower.
    fn is_settled(&self, sight: &impl Sight, tie: &Tie) -> bool {
        let agent = &*tie.of.followed;
        let mut visited = BTreeSet::from([&*tie.of.follower]);
        if sight.works(agent, &visited) {
            return false;
        }
        visited.insert(agent);
        !self
            .from(agent)
            .any(|next| self.reaches_work(sight, next, &visited))
    }

    fn handle(&mut self, sight: &impl Sight, index: usize, next: Option<Queued>) {
        let settled = self.is_settled(sight, &self.ties[index]);
        let tie = &mut self.ties[index];
        match next {
            None => {
                if tie.active && settled {
                    let told = tie.reported.is_enough();
                    self.settles(sight, index, None, told, true);
                }
            }
            Some(Queued::Active) => {
                tie.first = false;
                tie.turn = None;
                tie.answer = None;
                let except = BTreeSet::from([&*tie.of.follower]);
                tie.active |= sight.works(&tie.of.followed, &except);
            }
            Some(Queued::Changed { answer, told }) => {
                if answer.is_some() {
                    tie.answer.clone_from(&answer);
                }
                if tie.active && settled {
                    self.settles(sight, index, answer, told, false);
                }
            }
            Some(Queued::Asked(questions, answer)) => {
                tie.active = true;
                tie.first = false;
                self.ask(sight, index, questions.into(), answer);
            }
            Some(Queued::Ended {
                ending,
                told,
                first,
            }) => {
                if ending.answer.is_some() {
                    tie.answer.clone_from(&ending.answer);
                }
                if ending.turn.is_some() {
                    tie.turn.clone_from(&ending.turn);
                }
                match ending.how {
                    How::Completed => self.finishes(sight, index, ending, told, first),
                    How::Failed(error) => {
                        self.fails(
                            sight,
                            index,
                            ending.turn,
                            error,
                            false,
                            ending.answer,
                            first,
                        );
                    }
                    How::Canceled => {
                        let error = String::new();
                        self.fails(sight, index, ending.turn, error, true, ending.answer, first);
                    }
                }
            }
        }
    }

    /// The agent has no work any more, but no turn of it ended just now. It can still answer news
    /// from the follower. That only counts if `rechecked`, as in Paseo.
    fn settles(
        &mut self,
        sight: &impl Sight,
        index: usize,
        answer: Option<String>,
        told: bool,
        rechecked: bool,
    ) {
        let tie = &self.ties[index];
        let Some(view) = sight.view(&tie.of.followed) else {
            return;
        };
        let other = tie.turn.is_some() && view.last_turn.is_some() && tie.turn != view.last_turn;
        let ready = match view.status {
            Status::Idle | Status::Closed => true,
            Status::Running | Status::Initializing => rechecked,
            Status::Error => false,
        };
        // The end of the turn, or the error, is still to come.
        if other || !ready {
            return;
        }
        let ending = Ending {
            turn: view.last_turn.or_else(|| tie.turn.clone()),
            answer,
            ..Ending::default()
        };
        self.end(sight, index, ending, told, false, false);
    }

    fn finishes(
        &mut self,
        sight: &impl Sight,
        index: usize,
        ending: Ending,
        told: bool,
        first: bool,
    ) {
        if first && self.ties[index].first && ending.turn.is_none() {
            return;
        }
        if !self.is_settled(sight, &self.ties[index]) {
            self.ties[index].active = true;
            return;
        }
        self.end(sight, index, ending, told, first, !first);
    }

    /// Tells that the agent finished, unless the follower knows. `live` says that a turn ended
    /// just now.
    fn end(
        &mut self,
        sight: &impl Sight,
        index: usize,
        ending: Ending,
        told: bool,
        first: bool,
        live: bool,
    ) {
        let tie = &mut self.ties[index];
        let turn = ending.turn.or_else(|| tie.turn.clone());
        let known = turn.is_some() && turn == tie.of.last;
        if !tie.active && !live {
            // The daemon stopped before the follower heard of it.
            let missed = first && turn.is_some() && tie.of.last.is_some() && !known;
            if !missed {
                return;
            }
        }
        if known {
            return tie.rest();
        }
        let of = &tie.of;
        let own = turn
            .as_deref()
            .is_some_and(|turn| sight.came_from(&of.followed, turn, &of.follower));
        if own || told {
            tie.rest();
            if let Some(turn) = turn {
                self.note(index, turn);
            }
            return;
        }
        let view = sight.view(&of.followed);
        let turn = turn.unwrap_or_else(|| {
            let at = view.as_ref().map_or("", |view| &view.updated_at);
            format!("settled:{at}")
        });
        let answer = ending.answer.or_else(|| tie.answer.clone());
        let id = format!("{}:idle:{turn}", of.id);
        let telling = Telling::End {
            turn,
            finished: true,
        };
        self.tell(sight, index, id, Happened::Finished, answer, telling);
    }

    #[allow(clippy::too_many_arguments)] // The parts of an ending, which its caller took apart.
    fn fails(
        &mut self,
        sight: &impl Sight,
        index: usize,
        turn: Option<String>,
        error: String,
        canceled: bool,
        answer: Option<String>,
        first: bool,
    ) {
        let tie = &mut self.ties[index];
        if first && tie.first || !tie.active && turn.is_none() && !first {
            return;
        }
        let view = sight.view(&tie.of.followed);
        let error = Some(error).filter(|error| !error.trim().is_empty());
        let error = error.or_else(|| view.as_ref()?.error.clone());
        let turn = turn.unwrap_or_else(|| {
            let error = error.as_deref().unwrap_or("");
            match &view {
                Some(view) => format!("err:{}:{error}", view.updated_at),
                None => format!("err:{error}"),
            }
        });
        if tie.of.last.as_ref() == Some(&turn) {
            return tie.rest();
        }
        let (word, what) = if canceled {
            ("was canceled", Happened::Canceled(error))
        } else {
            ("errored", Happened::Failed(error))
        };
        let id = format!("{}:{word}:{turn}", tie.of.id);
        let telling = Telling::End {
            turn,
            finished: false,
        };
        self.tell(sight, index, id, what, answer, telling);
    }

    /// Tells the first question that the follower does not know.
    fn ask(
        &mut self,
        sight: &impl Sight,
        index: usize,
        mut questions: VecDeque<Request>,
        answer: Option<String>,
    ) {
        let tie = &self.ties[index];
        while let Some(question) = questions.front() {
            if !tie.asked.contains(&question.id) {
                let what = Happened::Asks(Box::new(question.clone()));
                let id = format!("{}:permission:{}", tie.of.id, question.id);
                let telling = Telling::Questions(questions, answer.clone());
                return self.tell(sight, index, id, what, answer, telling);
            }
            questions.pop_front();
        }
    }

    fn tell(
        &mut self,
        sight: &impl Sight,
        index: usize,
        id: String,
        what: Happened,
        answer: Option<String>,
        telling: Telling,
    ) {
        let tie = &mut self.ties[index];
        tie.telling = Some(telling);
        self.steps.push(Step::Tell(Notice {
            id,
            to: tie.of.follower.clone(),
            about: tie.of.followed.clone(),
            title: title(sight.view(&tie.of.followed).as_ref(), &tie.of.followed),
            what,
            answer,
            following: Some(tie.of.id.clone()),
        }));
    }

    fn note(&mut self, index: usize, turn: String) {
        let of = &mut self.ties[index].of;
        of.last = Some(turn.clone());
        self.steps.push(Step::Note {
            id: of.id.clone(),
            last: turn,
        });
    }

    /// The state of an agent for one that begins to follow it.
    fn look(&self, sight: &impl Sight, agent: &str) -> Queued {
        let view = sight.view(agent);
        let ended = |ending| Queued::Ended {
            ending,
            told: false,
            first: true,
        };
        let Some(view) = view else {
            return ended(Ending::default());
        };
        if !view.requests.is_empty() {
            return Queued::Asked(view.requests, view.answer);
        }
        if sight.works(agent, &BTreeSet::new()) || self.waits_for(agent) > 0 {
            return Queued::Active;
        }
        ended(Ending {
            how: match view.status {
                Status::Error => How::Failed(view.error.unwrap_or_default()),
                _ => How::Completed,
            },
            turn: view.last_turn,
            answer: view.answer,
            next_turn: false,
        })
    }

    fn find(&self, follower: &str, followed: &str) -> Option<usize> {
        self.ties
            .iter()
            .position(|tie| tie.of.follower == follower && tie.of.followed == followed)
    }

    fn from(&self, follower: &str) -> impl Iterator<Item = &Tie> {
        self.ties
            .iter()
            .filter(move |tie| tie.of.follower == follower)
    }

    fn to(&mut self, followed: &str) -> impl Iterator<Item = &mut Tie> {
        self.ties
            .iter_mut()
            .filter(move |tie| tie.of.followed == followed)
    }

    fn is_followed(&self, agent: &str) -> bool {
        self.ties.iter().any(|tie| tie.of.followed == agent)
    }

    fn forget(&mut self, index: usize) {
        let id = self.ties.remove(index).of.id;
        self.steps.push(Step::Forget { id });
    }

    fn forget_all(&mut self, which: impl Fn(&Following) -> bool) -> Vec<Following> {
        let gone = self.ties.extract_if(.., |tie| which(&tie.of));
        let gone: Vec<_> = gone.map(|tie| tie.of).collect();
        let forget = |of: &Following| Step::Forget { id: of.id.clone() };
        self.steps.extend(gone.iter().map(forget));
        gone
    }
}

impl Tie {
    fn hears(&mut self, event: Event, answer: Option<String>) {
        let told = self.reported.is_enough();
        let next = match event {
            Event::Tool { .. } => return,
            Event::Started => {
                self.reported.starts();
                Queued::Active
            }
            Event::Changed => {
                if matches!(self.queue.back(), Some(Queued::Changed { .. })) {
                    self.queue.pop_back();
                }
                Queued::Changed { answer, told }
            }
            Event::Asked(request) => Queued::Asked(vec![*request], answer),
            Event::Answered(id) => {
                self.asked.remove(&id);
                for queued in &mut self.queue {
                    if let Queued::Asked(questions, _) = queued {
                        questions.retain(|question| question.id != id);
                    }
                }
                self.queue.retain(
                    |queued| !matches!(queued, Queued::Asked(questions, _) if questions.is_empty()),
                );
                return;
            }
            Event::Ended(ending) => {
                self.reported.ends();
                if ending.next_turn && !matches!(ending.how, How::Failed(_)) {
                    Queued::Active
                } else {
                    Queued::Ended {
                        ending,
                        told,
                        first: false,
                    }
                }
            }
        };
        self.queue.push_back(next);
    }

    /// There is nothing to tell.
    fn rest(&mut self) {
        self.active = false;
        self.first = false;
    }
}

impl Gone<'_> {
    fn title(&self, sight: &impl Sight) -> String {
        let given = self.title.map(str::trim).filter(|title| !title.is_empty());
        given.map_or_else(
            || title(sight.view(self.agent).as_ref(), self.agent),
            str::to_owned,
        )
    }
}

fn is_here(sight: &impl Sight, agent: &str) -> bool {
    sight.view(agent).is_some_and(|view| !view.archived)
}

fn title(view: Option<&View>, agent: &str) -> String {
    let title = view.and_then(|view| view.title.clone());
    title.unwrap_or_else(|| agent.into())
}

fn gone_id(id: &str, end: End, restored: bool) -> String {
    let end = match (end, restored) {
        (End::Archived, false) => "archived",
        (End::Deleted, false) => "deleted",
        (End::Archived, true) => "was archived",
        (End::Deleted, true) => "was deleted",
    };
    format!("{id}:closed:{end}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::letters::From;
    use super::*;

    /// Agents "a" to "e". They work only when a test says so.
    #[derive(Default)]
    struct World {
        works: BTreeSet<&'static str>,
        gone: BTreeSet<&'static str>,
        /// Turns that came only from news about the last agent.
        news: BTreeSet<(&'static str, &'static str, &'static str)>,
        last_turns: BTreeMap<&'static str, &'static str>,
    }

    impl Sight for World {
        fn view(&self, agent: &str) -> Option<View> {
            (!self.gone.contains(agent)).then(|| View {
                title: Some(agent.to_uppercase()),
                status: if self.works.contains(agent) {
                    Status::Running
                } else {
                    Status::Idle
                },
                archived: false,
                last_turn: self.last_turns.get(agent).map(|&turn| turn.into()),
                answer: None,
                error: None,
                requests: vec![],
                updated_at: "now".into(),
            })
        }

        fn works(&self, agent: &str, _: &BTreeSet<&str>) -> bool {
            self.works.contains(agent)
        }

        fn came_from(&self, agent: &str, turn: &str, from: &str) -> bool {
            let mut news = self.news.iter();
            news.any(|&(one, that, source)| one == agent && that == turn && source == from)
        }
    }

    #[derive(Default)]
    struct Scene {
        world: World,
        follows: Follows,
        told: Vec<Notice>,
        last: BTreeMap<String, String>,
        /// Notices stay on their way until [`Self::arrive`].
        slow: bool,
    }

    impl Scene {
        fn follow(&mut self, follower: &str, followed: &str, active: bool) {
            let beginning = Beginning {
                active,
                first: false,
            };
            let following = Following {
                id: format!("{follower}-{followed}"),
                follower: follower.into(),
                followed: followed.into(),
                by_birth: follower == "a",
                last: None,
                since: "then".into(),
            };
            self.follows.follow(&self.world, following, beginning);
            self.settle();
        }

        fn settle(&mut self) {
            loop {
                let steps = self.follows.steps();
                if steps.is_empty() {
                    return;
                }
                for step in steps {
                    match step {
                        Step::Tell(notice) => {
                            self.told.push(notice);
                            if !self.slow {
                                self.arrive();
                            }
                        }
                        Step::Note { id, last } => drop(self.last.insert(id, last)),
                        Step::Forget { .. } | Step::Waits { .. } => {}
                    }
                }
            }
        }

        fn arrive(&mut self) {
            let id = self.told.last().and_then(|notice| notice.following.clone());
            if let Some(id) = id {
                self.follows.told(&self.world, &id);
            }
        }

        fn happens(&mut self, agent: &str, event: Event) {
            self.follows.happened(&self.world, agent, event);
            self.settle();
        }

        fn starts(&mut self, agent: &'static str) {
            self.world.works.insert(agent);
            self.happens(agent, Event::Started);
        }

        fn ends(&mut self, agent: &'static str, turn: &'static str) {
            self.world.works.remove(agent);
            self.ended(agent, turn, How::Completed);
        }

        fn ended(&mut self, agent: &'static str, turn: &'static str, how: How) {
            self.world.last_turns.insert(agent, turn);
            let ending = Ending {
                how,
                turn: Some(turn.into()),
                answer: Some(format!("{turn} done")),
                next_turn: false,
            };
            self.happens(agent, Event::Ended(ending));
        }

        fn waits(&self, agent: &str) -> usize {
            self.follows.waits_for(agent)
        }

        /// Who was told what about whom since the last call.
        fn news(&mut self) -> Vec<String> {
            let told = std::mem::take(&mut self.told).into_iter();
            let told = told.map(|notice| {
                let answer = notice
                    .answer
                    .map_or(String::new(), |answer| format!(" {answer}"));
                let what = match notice.what {
                    Happened::Finished => "finished",
                    Happened::Failed(_) => "failed",
                    Happened::Canceled(_) => "canceled",
                    Happened::Asks(_) => "asks",
                    Happened::Gone(_) => "gone",
                    Happened::Missed(..) => "missed",
                };
                format!("{}: {} {what}{answer}", notice.to, notice.about)
            });
            told.collect()
        }
    }

    #[test]
    fn a_follower_hears_about_every_turn() {
        let mut scene = Scene::default();
        scene.starts("b");
        scene.follow("a", "b", true);
        assert_eq!(scene.waits("a"), 1);
        scene.ends("b", "1");
        assert_eq!(scene.news(), ["a: b finished 1 done"]);
        assert_eq!(scene.waits("a"), 0);
        scene.starts("b");
        assert_eq!(scene.waits("a"), 1);
        scene.ends("b", "2");
        assert_eq!(scene.news(), ["a: b finished 2 done"]);
        assert_eq!(scene.last["a-b"], "2");
        // A turn can end before anyone sees that it began.
        scene.ends("b", "3");
        assert_eq!(scene.news(), ["a: b finished 3 done"]);
        scene.ended("b", "4", How::Canceled);
        scene.ended("b", "5", How::Failed("no".into()));
        assert_eq!(scene.news(), ["a: b canceled 4 done", "a: b failed 5 done"]);
    }

    #[test]
    fn a_follower_waits_until_nothing_wakes_the_agent_again() {
        let mut scene = Scene::default();
        scene.starts("b");
        scene.follow("a", "b", true);
        // Something goes on in the background.
        scene.ended("b", "1", How::Completed);
        assert_eq!((scene.news(), scene.waits("a")), (vec![], 1));
        scene.world.works.remove("b");
        scene.happens("b", Event::Changed);
        assert_eq!(scene.news(), ["a: b finished 1 done"]);

        // The agent waits for one that it follows itself.
        scene.follow("b", "c", false);
        scene.starts("c");
        scene.starts("b");
        scene.ends("b", "2");
        assert_eq!((scene.news(), scene.waits("a")), (vec![], 1));
        scene.slow = true;
        scene.ends("c", "3");
        assert_eq!(scene.news(), ["b: c finished 3 done"]);
        assert_eq!(scene.waits("a"), 1);
        scene.follows.told(&scene.world, "b-c");
        scene.settle();
        assert_eq!(scene.news(), ["a: b finished 2 done"]);
    }

    #[test]
    fn agents_that_follow_each_other_do_not_wait_forever() {
        let mut scene = Scene::default();
        scene.follow("c", "d", false);
        scene.follow("d", "c", false);
        scene.starts("c");
        assert_eq!((scene.waits("d"), scene.waits("c")), (1, 0));
        scene.ends("c", "1");
        assert_eq!((scene.waits("d"), scene.waits("c")), (0, 0));
        assert_eq!(scene.news(), ["d: c finished 1 done"]);
        // The answer to that news is none for the agent that it was about.
        scene.world.news.insert(("d", "2", "c"));
        scene.follow("e", "d", false);
        scene.starts("d");
        scene.ends("d", "2");
        assert_eq!(scene.news(), ["e: d finished 2 done"]);
        assert_eq!(scene.last["c-d"], "2");
    }

    #[test]
    fn an_agent_that_wrote_to_its_follower_is_not_announced() {
        let mut scene = Scene::default();
        scene.starts("b");
        scene.follow("a", "b", true);
        let sender = Sender::Agent(From {
            agent: "b".into(),
            ..From::default()
        });
        scene.follows.got_message(&scene.world, "a", Some(&sender));
        scene.ends("b", "1");
        assert_eq!(scene.news(), [""; 0]);
        scene.starts("b");
        scene.ends("b", "2");
        assert_eq!(scene.news(), ["a: b finished 2 done"]);
    }

    #[test]
    fn questions_are_told_once_and_only_while_they_are_open() {
        let mut scene = Scene::default();
        scene.starts("b");
        scene.follow("a", "b", true);
        let ask = |id: &str| {
            let request = json!({ "id": id, "provider": "p", "name": "Bash", "kind": "tool" });
            Event::Asked(Box::new(serde_json::from_value(request).unwrap()))
        };
        scene.slow = true;
        scene.happens("b", ask("1"));
        scene.happens("b", ask("2"));
        scene.happens("b", ask("3"));
        scene.happens("b", Event::Answered("2".into()));
        assert_eq!(scene.news(), ["a: b asks"]);
        scene.slow = false;
        scene.follows.told(&scene.world, "a-b");
        scene.settle();
        assert_eq!(scene.told[0].id, "a-b:permission:3");
        scene.happens("b", ask("3"));
        assert_eq!(scene.news(), ["a: b asks"]);
    }

    #[test]
    fn only_those_who_cannot_know_hear_that_an_agent_is_gone() {
        let mut scene = Scene::default();
        scene.starts("b");
        for follower in ["a", "c", "d"] {
            scene.follow(follower, "b", true);
        }
        let gone = Gone {
            agent: "b",
            title: Some("Bee"),
            end: End::Archived,
            by: Some("a"),
        };
        scene.follows.leaves("b");
        scene.world.works.remove("b");
        scene.ended("b", "1", How::Canceled);
        scene.follows.gone(&scene.world, gone, true, &["d"]);
        scene.settle();
        assert_eq!(scene.told[0].title, "Bee");
        assert_eq!(scene.news(), ["c: b gone"]);
        assert!(!scene.follows.is_following("c", "b"));

        scene.follow("a", "b", false);
        scene.follows.gone(&scene.world, gone, false, &[]);
        scene.settle();
        assert_eq!(scene.news(), [""; 0]);
        let writer = Sender::Agent(From {
            agent: "d".into(),
            ..From::default()
        });
        scene.follows.missed(&scene.world, gone, "m", &writer);
        scene.settle();
        assert_eq!(scene.news(), ["d: b missed"]);
    }

    #[test]
    fn another_parent_only_ends_what_began_with_the_birth() {
        let mut scene = Scene::default();
        scene.starts("b");
        scene.follow("a", "b", true);
        scene.follow("c", "b", true);
        scene.follows.detached(&scene.world, "b");
        scene.settle();
        assert_eq!((scene.waits("a"), scene.waits("c")), (0, 1));
        scene.world.gone.insert("c");
        scene.ends("b", "1");
        assert_eq!(scene.news(), [""; 0]);
        assert!(!scene.follows.is_following("c", "b"));
    }

    #[test]
    fn a_restart_only_catches_up_on_news_that_was_missed() {
        let restored = |last: Option<&str>, turn: &'static str, gone: bool| {
            let mut scene = Scene::default();
            scene.world.last_turns.insert("b", turn);
            if gone {
                scene.world.gone.insert("b");
            }
            let following = Following {
                id: "x".into(),
                follower: "a".into(),
                followed: "b".into(),
                by_birth: true,
                last: last.map(str::to_owned),
                since: "then".into(),
            };
            scene.follows.restore(&scene.world, following);
            scene.settle();
            scene.news()
        };
        assert_eq!(restored(Some("1"), "1", false), [""; 0]);
        assert_eq!(restored(Some("1"), "2", false), ["a: b finished"]);
        assert_eq!(restored(None, "1", false), ["a: b finished"]);
        assert_eq!(restored(None, "1", true), ["a: b gone"]);
        assert_eq!(restored(Some("1"), "1", true), [""; 0]);
    }
}
