use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use crate::round::{Page, Run, Start};
use crate::wants::Asked;
use crate::{
    Agent, Answer, ArchivedAgent, Host, Known, Place, Ticket, Wants, Workspace, agents, workspaces,
};

/// Something in the archive that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found<H> {
    Agent(Rc<ArchivedAgent<H>>),
    Workspace {
        workspace: Rc<Workspace<H>>,
        /// The agent that it was found by.
        through: Option<Rc<Agent>>,
    },
}

/// Which one it is, whatever else about it changes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key<H> {
    Agent { host: H, id: String },
    Workspace(Place<H>),
}

/// Where the search looks. Each comes in the list before the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Agents,
    Workspaces,
}

/// What to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope<H> {
    /// Also workspaces that the user did not start.
    pub with_background: bool,
    /// Also the archived agents of this workspace.
    pub agents_of: Option<Place<H>>,
}

/// Which source goes on at the end of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pages {
    All,
    OnlyWorkspaces,
}

/// A host did not answer. What it knows is missing in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub source: Source,
    pub reason: String,
}

/// Somebody is typing. See [`Search::pause`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pause(u64);

/// A search in the archive while its list is open. What is in the list stays where it is, and
/// everything that comes later is put below it.
#[derive(Debug)]
pub struct Search<H> {
    rows: Vec<Row<H>>,
    failures: Vec<(u64, Failure)>,
    round: Option<Round<H>>,
    rounds: u64,
    has_landed: bool,
    wants: Vec<Wants<H>>,
    seen: Seen<H>,
}

#[derive(Debug)]
struct Row<H> {
    key: Key<H>,
    found: Found<H>,
    /// It was not there at once.
    came_later: bool,
}

/// What the search does since something was typed last.
#[derive(Debug)]
struct Round<H> {
    id: u64,
    typed: String,
    search: paseo_text_match::Search,
    scope: Scope<H>,
    agents: Run<H>,
    workspaces: Run<H>,
    gone: BTreeSet<Key<H>>,
    is_paused: bool,
    loads_older: bool,
    /// To load as soon as all sources have answered.
    then_loads: Option<Pages>,
}

/// What the search saw of the hosts, to notice when that changes.
#[derive(Debug)]
struct Seen<H> {
    hosts: Vec<Host<H>>,
    with_latest: Vec<H>,
    /// The workspace whose agents were listed last, and whether its host had told them.
    agents_of: Option<(Place<H>, bool)>,
    /// All that was ever found, and whether it came back since.
    found: BTreeMap<Key<H>, bool>,
}

impl<H> From<workspaces::Hit<H>> for Found<H> {
    fn from((workspace, through): workspaces::Hit<H>) -> Self {
        Self::Workspace { workspace, through }
    }
}

impl<H: Clone> Found<H> {
    pub fn key(&self) -> Key<H> {
        match self {
            Self::Agent(agent) => Key::Agent {
                host: agent.place.host.clone(),
                id: agent.id.clone(),
            },
            Self::Workspace { workspace, .. } => Key::Workspace(workspace.place.clone()),
        }
    }
}

impl<H: PartialEq> Round<H> {
    const fn runs(&self) -> [&Run<H>; 2] {
        [&self.agents, &self.workspaces]
    }

    const fn run(&mut self, source: Source) -> &mut Run<H> {
        match source {
            Source::Agents => &mut self.agents,
            Source::Workspaces => &mut self.workspaces,
        }
    }

    fn has_answers(&self) -> bool {
        self.runs().iter().all(|run| run.has_ended)
    }

    fn still_fits(&self, found: &Found<H>) -> bool {
        match found {
            Found::Agent(agent) => {
                self.scope.agents_of.as_ref() == Some(&agent.place)
                    && agents::fits(&self.search, agent)
            }
            Found::Workspace { workspace, .. } => workspaces::fits(&self.search, workspace),
        }
    }
}

impl<H> Host<H> {
    /// Whether it tells which workspaces it archived last.
    pub(crate) fn tells_workspaces(&self) -> bool {
        self.workspaces == crate::Lists::Workspaces && self.tells_latest
    }
}

fn with_latest<H: Clone>(hosts: &[Host<H>], known: &impl Known<H>) -> Vec<H> {
    let hosts = hosts.iter().filter(|host| host.tells_workspaces());
    let hosts = hosts.filter(|host| known.latest_workspaces(&host.id).is_some());
    hosts.map(|host| host.id.clone()).collect()
}

const SOURCES: [Source; 2] = [Source::Agents, Source::Workspaces];

impl<H: Clone + Ord> Search<H> {
    /// How long to wait after a letter before the hosts are asked.
    pub const PAUSE: Duration = Duration::from_millis(200);

    pub fn new(known: &impl Known<H>) -> Self {
        let hosts = known.hosts();
        Self {
            rows: vec![],
            failures: vec![],
            round: None,
            rounds: 0,
            has_landed: false,
            wants: vec![],
            seen: Seen {
                with_latest: with_latest(&hosts, known),
                hosts,
                agents_of: None,
                found: BTreeMap::new(),
            },
        }
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &Found<H>> {
        self.rows.iter().map(|row| &row.found)
    }

    /// Some answers are still to come, so an empty list does not mean that there is nothing.
    pub fn is_pending(&self) -> bool {
        self.round
            .as_ref()
            .is_some_and(|round| !round.has_answers())
    }

    /// Everything has answered once for what was typed.
    pub const fn has_landed(&self) -> bool {
        self.has_landed
    }

    pub fn has_older(&self) -> bool {
        self.round.as_ref().is_some_and(|round| {
            let mut older = round
                .runs()
                .into_iter()
                .filter_map(|run| run.older.as_ref());
            older.any(|older| !older.has_ended)
        })
    }

    pub fn loads_older(&self) -> bool {
        self.round.as_ref().is_some_and(|round| round.loads_older)
    }

    pub fn failures(&self) -> impl ExactSizeIterator<Item = &Failure> {
        self.failures.iter().map(|(_, failure)| failure)
    }

    /// What to ask the hosts now. Take them after every call that changes the search.
    pub fn take_wants(&mut self) -> Vec<Wants<H>> {
        std::mem::take(&mut self.wants)
    }

    /// While somebody types, the hosts are not asked. Come back with it after [`Self::PAUSE`].
    pub fn pause(&self) -> Option<Pause> {
        let round = self.round.as_ref()?;
        round.is_paused.then_some(Pause(round.id))
    }

    pub fn go_on(&mut self, pause: Pause) {
        if self.pause() == Some(pause) {
            self.start();
        }
    }

    /// Lists what fits. What is already known is there at once.
    pub fn ask(&mut self, typed: &str, scope: Scope<H>, known: &impl Known<H>) {
        self.begin(typed, scope, known, false);
    }

    fn begin(&mut self, typed: &str, scope: Scope<H>, known: &impl Known<H>, keeps_rows: bool) {
        self.rounds += 1;
        self.wants.clear();
        self.failures.clear();
        self.has_landed &= keeps_rows;
        let id = self.rounds;
        let search = paseo_text_match::Search::new(typed);
        let words = paseo_text_match::trim(typed);
        if let Some(place) = &scope.agents_of
            && self.seen.agents_of.as_ref().map(|(place, _)| place) != Some(place)
            && known
                .hosts()
                .iter()
                .any(|host| host.id == place.host && host.tells_latest)
        {
            let is_told = known.latest_agents(place).is_some();
            self.seen.agents_of = Some((place.clone(), is_told));
        }
        let agents = Start::agents(id, &search, words, &scope, known);
        let workspaces = Start::workspaces(id, &search, words, &scope, known);
        for held in agents.run.held.iter().chain(&workspaces.run.held) {
            self.see(held);
        }
        let before = self.round.replace(Round {
            id,
            typed: typed.to_owned(),
            search,
            scope,
            agents: agents.run,
            workspaces: workspaces.run,
            gone: BTreeSet::new(),
            is_paused: false,
            loads_older: false,
            then_loads: None,
        });
        let now: Vec<_> = agents.now.into_iter().chain(workspaces.now).collect();
        self.see(&now);
        let old = std::mem::take(&mut self.rows);
        if keeps_rows {
            self.rows = old;
            self.place(now, false);
        } else {
            self.place(now, false);
            let Some(round) = &self.round else { return };
            // Without anything typed it is another list.
            if !round.search.is_empty() {
                let keys: BTreeSet<_> = self.rows.iter().map(|row| row.key.clone()).collect();
                let old = old.into_iter().filter(|row| {
                    row.came_later && !keys.contains(&row.key) && round.still_fits(&row.found)
                });
                self.rows.extend(old);
            }
        }
        let Some(round) = &mut self.round else { return };
        let is_typing = before.is_some_and(|before| before.typed != typed);
        if is_typing && !round.search.is_empty() && !round.has_answers() {
            round.is_paused = true;
        } else {
            self.start();
        }
    }

    fn start(&mut self) {
        let Some(round) = &mut self.round else { return };
        round.is_paused = false;
        for source in SOURCES {
            self.wants.append(&mut round.run(source).wants);
        }
        for source in SOURCES {
            self.end(source);
        }
        self.land();
    }

    /// The source may have no more to wait for.
    fn end(&mut self, source: Source) {
        let Some(round) = &mut self.round else { return };
        let run = round.run(source);
        if run.has_ended || run.waits_for > 0 {
            self.release();
            return;
        }
        run.has_ended = true;
        if let Some(reason) = run.failed.take() {
            self.fail(source, reason);
        }
        self.release();
        if let Some(round) = &mut self.round
            && round.has_answers()
            && let Some(pages) = round.then_loads.take()
        {
            self.load(pages);
        }
    }

    /// Shows what came, up to the first source that still waits for something.
    fn release(&mut self) {
        for source in SOURCES {
            let Some(round) = &mut self.round else { return };
            let run = round.run(source);
            let has_ended = run.has_ended;
            for found in std::mem::take(&mut run.held) {
                self.place(found, true);
            }
            if !has_ended {
                return;
            }
        }
    }

    fn see(&mut self, found: &[Found<H>]) {
        for found in found {
            self.seen.found.entry(found.key()).or_insert(false);
        }
    }

    /// Puts them at the end, without those that are there already.
    fn place(&mut self, found: Vec<Found<H>>, came_later: bool) {
        let mut taken: BTreeSet<_> = self.rows.iter().map(|row| row.key.clone()).collect();
        if let Some(round) = &self.round {
            taken.extend(round.gone.iter().cloned());
        }
        for found in found {
            let key = found.key();
            if taken.insert(key.clone()) {
                self.rows.push(Row {
                    key,
                    found,
                    came_later,
                });
            }
        }
    }

    fn fail(&mut self, source: Source, reason: String) -> u64 {
        let id = self.failures.last().map_or(0, |(id, _)| id + 1);
        self.failures.push((id, Failure { source, reason }));
        id
    }

    fn land(&mut self) {
        self.has_landed |= !self.is_pending();
    }

    /// Brings an answer, or why there is none.
    pub fn answer<A: Answer<H>>(
        &mut self,
        ticket: Ticket<A>,
        answer: Result<A, String>,
        known: &impl Known<H>,
    ) {
        let Ticket {
            round: id,
            source,
            is_older,
            ..
        } = ticket;
        let Some(round) = self.round.as_mut().filter(|round| round.id == id) else {
            return;
        };
        let run = match source {
            Source::Agents => &mut round.agents,
            Source::Workspaces => &mut round.workspaces,
        };
        let answer = answer.map(|answer| {
            let asked = Asked {
                search: &round.search,
                older: run.older.as_mut(),
                is_older,
            };
            answer.read(asked, known)
        });
        if is_older {
            round.loads_older = false;
            let old = round.run(source).older_failed.take();
            self.failures.retain(|(id, _)| Some(*id) != old);
            match answer {
                Ok(found) => {
                    self.see(&found);
                    self.place(found, true);
                }
                Err(reason) => self.fail_older(source, reason),
            }
        } else {
            run.waits_for -= 1;
            match answer {
                Ok(found) => {
                    run.held.push(found.clone());
                    self.see(&found);
                }
                Err(reason) => {
                    if let Some(older) = &mut run.older {
                        older.break_off(&reason);
                    }
                    run.failed.get_or_insert(reason);
                }
            }
            self.end(source);
        }
        self.land();
    }

    fn fail_older(&mut self, source: Source, reason: String) {
        let id = self.fail(source, reason);
        if let Some(round) = &mut self.round {
            round.run(source).older_failed = Some(id);
        }
    }

    /// The end of the list came into view.
    pub fn load_older(&mut self, pages: Pages) {
        let Some(round) = &mut self.round else { return };
        let mut runs = SOURCES.into_iter().filter(|source| pages.has(*source));
        let has_older = runs.any(|source| {
            let older = round.run(source).older.as_ref();
            older.is_some_and(|older| !older.has_ended)
        });
        if round.loads_older || !has_older {
            return;
        }
        if round.has_answers() {
            self.load(pages);
        } else {
            round.then_loads = Some(pages);
        }
    }

    /// Asks the first source that has more for its next page.
    fn load(&mut self, pages: Pages) {
        for source in SOURCES.into_iter().filter(|source| pages.has(*source)) {
            let Some(round) = &mut self.round else { return };
            let id = round.id;
            let run = round.run(source);
            let Some(older) = run.older.as_mut().filter(|older| !older.has_ended) else {
                continue;
            };
            match older.next(id) {
                Page::Nothing => older.has_ended = true,
                Page::Asks(wants) => {
                    round.loads_older = true;
                    self.wants.push(wants);
                    return;
                }
                Page::Fails(reason) => {
                    let old = run.older_failed.take();
                    self.failures.retain(|(id, _)| Some(*id) != old);
                    self.fail_older(source, reason);
                    return;
                }
            }
        }
    }

    /// Something about the hosts may have changed. What came back from the archive leaves the
    /// list. If a host connected, or told what it archived, the search asks again, and only what
    /// is new comes below the rest.
    pub fn update(&mut self, known: &impl Known<H>) {
        self.let_go(Source::Agents, known);
        let hosts = known.hosts();
        let with_latest = with_latest(&hosts, known);
        let has_connected = hosts != self.seen.hosts;
        let mut has_told = with_latest
            .iter()
            .any(|host| !self.seen.with_latest.contains(host));
        if let Some((place, was_told)) = &mut self.seen.agents_of {
            let is_told = known.latest_agents(place).is_some();
            has_told |= is_told && !*was_told;
            *was_told = is_told;
        }
        self.seen.hosts = hosts;
        self.seen.with_latest = with_latest;
        if (has_connected || has_told)
            && let Some(round) = &self.round
        {
            let (typed, scope) = (round.typed.clone(), round.scope.clone());
            self.begin(&typed, scope, known, true);
        }
        self.let_go(Source::Workspaces, known);
    }

    fn let_go(&mut self, source: Source, known: &impl Known<H>) {
        let Some(round) = &mut self.round else { return };
        for (key, was_back) in &mut self.seen.found {
            let is_back = match (key, source) {
                (Key::Workspace(place), Source::Workspaces) => {
                    let is_back = known.has_workspace(place);
                    let is_new = is_back && !*was_back;
                    *was_back = is_back;
                    is_new
                }
                (Key::Agent { host, id }, Source::Agents) => {
                    // The original tells this only once, also if it is archived again.
                    let is_new = !*was_back && known.has_agent(host, id);
                    *was_back |= is_new;
                    is_new
                }
                _ => false,
            };
            if is_back {
                round.gone.insert(key.clone());
            }
        }
        let gone = &round.gone;
        self.rows.retain(|row| !gone.contains(&row.key));
    }
}

impl Pages {
    fn has(self, source: Source) -> bool {
        self == Self::All || source == Source::Workspaces
    }
}
