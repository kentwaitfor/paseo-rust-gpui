//! The terminals of this daemon, and the clients that watch what they show.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use futures_util::future::join_all;
use indexmap::IndexMap;
use paseo_core::agents::Standing;
use paseo_core::suggestions::holds;
use paseo_screen::{InputModes, Palette, Size};
use paseo_terminals::{
    Activity, Attention, Cut, Environment, Id, Lines, Listed, News, Opened, Reported,
    Request as Opening, Revision, Start, Working,
};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::terminal_worker::{
    Hear, Heard, Known as OfWorker, Launch, Member, Newer, NoWorker, ReapError, Reply, Request,
    Unanswered, Workers,
};
use crate::updates::{TerminalNotice, Update, Updates};

mod places;

pub use places::{Place, Places, is_within};

/// How long a program has to end by itself, and then by force.
const PATIENCE: Duration = Duration::from_secs(2);
const PATIENCE_WITH_FORCE: Duration = Duration::from_secs(1);
/// The same for a workspace that is put away.
const PATIENCE_FOR_WORKSPACE: Duration = Duration::from_millis(1500);

/// How long a new shell has to show that it listens to what is typed.
pub const FIRST_OUTPUT: Duration = Duration::from_millis(1500);

const DEFAULT_SIZE: Size = Size::new(80, 24);

/// A terminal to open.
pub struct Wish {
    /// A whole path.
    pub cwd: String,
    pub workspace: String,
    pub name: Option<String>,
    pub title: Option<String>,
    /// Variables for the program, besides those that every terminal has.
    pub environment: Environment,
    /// A program with its arguments, instead of the shell.
    pub command: Option<(String, Vec<String>)>,
    pub palette: Option<Palette>,
    pub size: Option<Size>,
}

/// How a terminal shows in lists.
#[derive(Debug, Clone)]
pub struct Shown {
    pub opened: Opened,
    pub title: Option<String>,
    pub activity: Option<Activity>,
}

impl Shown {
    /// What the terminal adds to its workspace, and since when.
    pub fn standing(&self) -> Option<(Standing, String)> {
        let activity = self.activity?;
        let since = jiff::Timestamp::try_from(activity.since).unwrap_or_default();
        Some((standing(activity)?, format!("{since:.3}")))
    }
}

fn standing(activity: Activity) -> Option<Standing> {
    match activity.working {
        Working::Yes => Some(Standing::Running),
        Working::No(attention) => attention.map(|attention| match attention {
            Attention::Finished => Standing::Attention,
            Attention::NeedsInput => Standing::NeedsInput,
        }),
    }
}

/// What a client that watches a terminal gets.
#[derive(Debug, Clone)]
pub enum Event {
    Output(Arc<str>, Revision),
    /// Some output is missing, so the client needs the screen. This brings its keyboard up to date.
    Again(String),
    /// Nothing follows.
    Ended,
}

/// How a connection asks for a size or for colors. Several clients can show the same terminal, and
/// it follows the one that used it last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    /// The user turned to the terminal on this client.
    Claim,
    /// This client looks different now, which only counts if the terminal follows it.
    Update,
}

/// What a follower of a terminal hears. The code is `None` if nobody knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happened {
    /// A command in the shell ended.
    CommandEnded(Option<i64>),
    /// The terminal is gone, and nothing follows.
    Ended(Option<i64>),
}

/// Says whether it wants to hear more. It must not ask about terminals itself.
type Follower = Box<dyn FnMut(Happened) -> bool + Send>;

/// Why a terminal could not be opened, or did not do what it was asked.
#[derive(Debug, thiserror::Error)]
pub enum Failed {
    #[error(transparent)]
    NoWorker(#[from] NoWorker),
    #[error(transparent)]
    Unanswered(#[from] Unanswered),
}

struct Entry {
    shown: Shown,
    /// Brings the keyboard of a client that joins now up to date.
    preamble: String,
    /// By the session of the client.
    watchers: Vec<(String, mpsc::UnboundedSender<Event>)>,
    followers: Vec<Follower>,
    /// Its program has written something.
    has_written: bool,
    /// The worker that has it.
    member: Arc<Member>,
}

/// By their folders, in the order in which these got their first terminal.
type Known = IndexMap<String, Vec<Entry>>;

/// The connections that a terminal follows.
#[derive(Default)]
struct Owners {
    size: Option<Uuid>,
    palette: Option<Uuid>,
}

/// What the workers told.
#[derive(Default)]
struct Hub {
    known: Mutex<Known>,
    /// What the programs in each terminal show to report what they do.
    tokens: Mutex<HashMap<Id, String>>,
}

pub struct Terminals {
    workers: Workers,
    start: Start,
    hub: Arc<Hub>,
    /// Held while a terminal changes, so that it ends up as its last owner wants it.
    owners: Mutex<HashMap<Id, Owners>>,
    /// Where programs report what they do.
    reports: Option<String>,
    /// Variables for all terminals in a folder.
    environments: Mutex<HashMap<PathBuf, Environment>>,
}

impl Terminals {
    /// Takes over the terminals of the daemon before this one. `reports` is the address where
    /// programs report what they do.
    pub async fn load(
        home: PathBuf,
        launch: Launch,
        start: Start,
        reports: Option<String>,
        updates: Arc<Updates>,
    ) -> Self {
        let hub = Arc::<Hub>::default();
        let hearing = Arc::clone(&hub);
        let hear: Hear = Arc::new(move |member, heard| {
            // The worker waits for this, so clients hear everything in the right order.
            let mut known = lock(&hearing.known);
            for update in hearing.hear(&mut known, member, heard) {
                updates.publish(update);
            }
        });
        Self {
            workers: Workers::start(home, launch, hear).await,
            start,
            hub,
            owners: Mutex::default(),
            environments: Mutex::default(),
            reports,
        }
    }

    /// Set when a later Paseo has all terminals. Then this daemon knows none of them.
    pub fn newer(&self) -> Option<&Newer> {
        self.workers.newer()
    }

    /// All terminals that open in a folder from now on have these variables.
    pub fn remember_environment(&self, folder: &str, environment: Environment) {
        lock(&self.environments).insert(folder.into(), environment);
    }

    /// The folder that is closest around the terminal counts.
    fn environment_in(&self, folder: &str) -> Environment {
        let environments = lock(&self.environments);
        let mut around = Path::new(folder).ancestors();
        let found = around.find_map(|folder| environments.get(folder));
        found.cloned().unwrap_or_default()
    }

    /// Opens a terminal for a client on the connection `by`.
    pub async fn open(&self, wish: Wish, by: Uuid) -> Result<Shown, Failed> {
        let member = self.workers.current().await?;
        let id = Uuid::new_v4().to_string();
        let token = BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let mut environment = self.environment_in(&wish.cwd);
        environment.extend(wish.environment);
        environment.extend([
            ("PASEO_TERMINAL_ID".into(), id.clone()),
            ("PASEO_WORKSPACE_ID".into(), wish.workspace.clone()),
            ("PASEO_ACTIVITY_TOKEN".into(), token.clone()),
        ]);
        if let Some(reports) = &self.reports {
            environment.insert("PASEO_TERMINAL_ACTIVITY_URL".into(), reports.clone());
        }
        let id = Id::new(&id);
        lock(&self.hub.tokens).insert(id.clone(), token.clone());
        let terminal = Box::new(Opening {
            id: id.clone(),
            cwd: wish.cwd,
            workspace: wish.workspace,
            name: wish.name,
            title: wish.title,
            command: wish.command,
            environment,
            start: self.start.clone(),
            size: wish.size.unwrap_or(DEFAULT_SIZE),
            palette: wish.palette.unwrap_or_default(),
        });
        let opened = match member.ask(Request::Open { terminal, token }).await {
            Ok(Reply::Opened(opened, title)) => Ok((opened, title)),
            other => Err(other.err().unwrap_or(Unanswered::Closed)),
        };
        let (opened, title) = opened.inspect_err(|_| {
            lock(&self.hub.tokens).remove(&id);
        })?;
        if wish.palette.is_some() {
            self.owners().entry(opened.id.clone()).or_default().palette = Some(by);
        }
        Ok(Shown {
            opened,
            title,
            activity: None,
        })
    }

    pub fn has(&self, id: &Id) -> bool {
        find(&mut self.known(), id).is_some()
    }

    /// What the program in the terminal asked for about its input.
    pub fn input_modes(&self, id: &Id) -> Option<InputModes> {
        let mut known = self.known();
        let entry = find(&mut known, id)?;
        Some(InputModes::from_preamble(&entry.preamble))
    }

    pub fn all(&self) -> Vec<Shown> {
        let known = self.known();
        known
            .values()
            .flatten()
            .map(|one| one.shown.clone())
            .collect()
    }

    /// The terminals in a folder and below it.
    pub fn below(&self, folder: &str) -> Vec<Shown> {
        let known = self.known();
        let inside = known.iter().filter(|(cwd, _)| holds(folder, cwd));
        let inside = inside.flat_map(|(_, entries)| entries);
        inside.map(|one| one.shown.clone()).collect()
    }

    /// Nothing happens if there is no such terminal. The same goes for what follows.
    pub fn input(&self, id: &Id, text: &str) {
        self.tell(id, |terminal| Request::Input {
            terminal,
            text: text.to_owned(),
        });
    }

    pub fn resize(&self, id: &Id, size: Size, intent: Intent, by: Uuid) {
        self.follow(
            id,
            intent,
            by,
            |owners| &mut owners.size,
            || {
                self.tell(id, |terminal| Request::Resize { terminal, size });
            },
        );
    }

    pub fn set_palette(&self, id: &Id, palette: Palette, intent: Intent, by: Uuid) {
        self.follow(
            id,
            intent,
            by,
            |owners| &mut owners.palette,
            || {
                self.tell(id, |terminal| Request::Palette { terminal, palette });
            },
        );
    }

    fn follow(
        &self,
        id: &Id,
        intent: Intent,
        by: Uuid,
        owner: impl FnOnce(&mut Owners) -> &mut Option<Uuid>,
        change: impl FnOnce(),
    ) {
        let mut owners = self.owners();
        if !self.has(id) {
            owners.remove(id);
            return;
        }
        let owner = owner(owners.entry(id.clone()).or_default());
        if intent == Intent::Claim {
            *owner = Some(by);
        }
        if *owner == Some(by) {
            change();
        }
    }

    /// `false` if there is no such terminal.
    pub async fn rename(&self, id: &Id, title: &str) -> Result<bool, Unanswered> {
        let request = |terminal| Request::Rename {
            terminal,
            title: title.to_owned(),
        };
        let reply = self.ask(id, request).await?;
        Ok(matches!(reply, Some(Reply::Renamed(true))))
    }

    /// A program in the terminal says what it does. Returns when lists show it. `false` without
    /// the right token.
    pub async fn report(
        &self,
        id: &Id,
        token: &str,
        reported: Reported,
    ) -> Result<bool, Unanswered> {
        let is_right = lock(&self.hub.tokens)
            .get(id)
            .is_some_and(|own| own == token);
        if !is_right {
            return Ok(false);
        }
        let request = |terminal| Request::Report { terminal, reported };
        Ok(self.ask(id, request).await?.is_some())
    }

    /// The user looks at the terminal.
    pub fn seen(&self, id: &Id) {
        let shown = find(&mut self.known(), id).map(|one| one.shown.clone());
        // Paseo asks its worker only if there is something to see.
        if let Some(Working::No(Some(_))) =
            shown.and_then(|one| one.activity).map(|now| now.working)
        {
            self.tell(id, Request::Seen);
        }
    }

    /// The user has seen what finished in this workspace. Open questions stay. Returns when lists
    /// show it.
    pub async fn seen_in(&self, workspace: &str) -> Result<(), Unanswered> {
        let of_workspace = |one: &Shown| one.opened.workspace == workspace;
        let finished = Working::No(Some(Attention::Finished));
        for one in self.all().iter().filter(|one| of_workspace(one)) {
            if one.activity.is_some_and(|now| now.working == finished) {
                self.ask(&one.opened.id, Request::Seen).await?;
            }
        }
        Ok(())
    }

    /// The lines from `start` to `end`, with both of them. Negative numbers count from the end.
    pub async fn lines(
        &self,
        id: &Id,
        start: Option<i64>,
        end: Option<i64>,
    ) -> Result<Lines, Unanswered> {
        let request = |terminal| Request::Lines {
            terminal,
            start,
            end,
        };
        Ok(match self.ask(id, request).await? {
            Some(Reply::Lines(lines)) => lines,
            _ => Lines::default(),
        })
    }

    /// The screen, with at most this many lines of the history. `None` if the terminal is gone.
    pub async fn cut(&self, id: &Id, history: Option<usize>) -> Result<Option<Cut>, Unanswered> {
        let request = |terminal| Request::Cut { terminal, history };
        Ok(match self.ask(id, request).await? {
            Some(Reply::Cut(cut)) => cut,
            _ => None,
        })
    }

    /// What a client gets from now on, and what brings its keyboard up to date.
    pub fn watch(
        &self,
        id: &Id,
        session: &str,
    ) -> Option<(mpsc::UnboundedReceiver<Event>, String)> {
        let mut known = self.known();
        let entry = find(&mut known, id)?;
        let (sender, events) = mpsc::unbounded_channel();
        entry.watchers.push((session.to_owned(), sender));
        Some((events, entry.preamble.clone()))
    }

    /// Calls `follower` for what happens in the terminal. `false` if there is no such terminal.
    pub fn follow_up(
        &self,
        id: &Id,
        follower: impl FnMut(Happened) -> bool + Send + 'static,
    ) -> bool {
        let mut known = self.known();
        let entry = find(&mut known, id);
        entry.is_some_and(|entry| {
            entry.followers.push(Box::new(follower));
            true
        })
    }

    /// Waits until the program in the terminal has written something, but not longer than `limit`.
    pub async fn first_output(&self, id: &Id, limit: Duration) {
        let mut events = {
            let mut known = self.known();
            let Some(entry) = find(&mut known, id).filter(|entry| !entry.has_written) else {
                return;
            };
            let (sender, events) = mpsc::unbounded_channel();
            entry.watchers.push((String::new(), sender));
            events
        };
        // Any event means that there is nothing more to wait for.
        let _ = tokio::time::timeout(limit, events.recv()).await;
    }

    /// Asks a terminal's program to end and takes the terminal away at once.
    pub fn kill(&self, id: &Id) {
        self.tell(id, Request::Kill);
        self.owners().remove(id);
    }

    /// Returns when the terminal's program has ended. The session that asks sees it end at once.
    pub async fn end(&self, id: &Id, session: &str) -> Result<(), Failed> {
        if let Some(newer) = self.newer() {
            return Err(NoWorker::from(newer.clone()).into());
        }
        Ok(self.end_within(id, session, PATIENCE_WITH_FORCE).await?)
    }

    /// Ends the terminals of a workspace.
    pub async fn end_all_of(&self, workspace: &str, session: &str) {
        let all = self.all().into_iter().map(|one| one.opened);
        let own: Vec<_> = all.filter(|one| one.workspace == workspace).collect();
        let ends = own
            .iter()
            .map(|one| self.end_within(&one.id, session, PATIENCE_FOR_WORKSPACE));
        for ended in join_all(ends).await {
            if let Err(error) = ended {
                tracing::warn!(%error, workspace, "a terminal of an archived workspace may go on");
            }
        }
    }

    async fn end_within(
        &self,
        id: &Id,
        session: &str,
        limit_of_force: Duration,
    ) -> Result<(), Unanswered> {
        if let Some(entry) = find(&mut self.known(), id) {
            for (_, watcher) in entry.watchers.extract_if(.., |(of, _)| of == session) {
                let _ = watcher.send(Event::Ended);
            }
        }
        let request = |terminal| Request::End {
            terminal,
            limit: PATIENCE,
            limit_of_force,
        };
        let ended = self.ask(id, request).await;
        self.owners().remove(id);
        ended.map(|_| ())
    }

    /// Ends all terminals, also those that this daemon cannot use.
    pub async fn close(&self) -> Result<(), ReapError> {
        self.workers.close().await
    }

    /// Leaves the terminals to the next daemon.
    pub async fn leave(&self) {
        self.workers.leave().await;
    }

    fn member_of(&self, id: &Id) -> Option<Arc<Member>> {
        find(&mut self.known(), id).map(|one| Arc::clone(&one.member))
    }

    /// `false` if there is no such terminal.
    fn tell(&self, id: &Id, request: impl FnOnce(Id) -> Request) -> bool {
        let member = self.member_of(id);
        if let Some(member) = &member {
            member.tell(request(id.clone()));
        }
        member.is_some()
    }

    async fn ask(
        &self,
        id: &Id,
        request: impl FnOnce(Id) -> Request,
    ) -> Result<Option<Reply>, Unanswered> {
        match self.member_of(id) {
            Some(member) => Ok(Some(member.ask(request(id.clone())).await?)),
            None => Ok(None),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        lock(&self.hub.known)
    }

    fn owners(&self) -> MutexGuard<'_, HashMap<Id, Owners>> {
        lock(&self.owners)
    }
}

/// What terminals of this daemon start from. `cli` is Paseo's command line program.
pub fn start(cli: Option<&str>) -> Start {
    let text = |text: std::ffi::OsString| text.to_string_lossy().into_owned();
    let environment = std::env::vars_os().map(|(name, value)| (text(name), text(value)));
    let cli = cli.map(str::trim).filter(|cli| !cli.is_empty());
    let whole = |cli: &str| std::path::absolute(cli).unwrap_or_else(|_| PathBuf::from(cli));
    Start {
        environment: environment.collect(),
        cli: cli.map(|cli| whole(cli).to_string_lossy().into_owned()),
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is a single step, so what is inside is whole after a panic.
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

fn find<'a>(known: &'a mut Known, id: &Id) -> Option<&'a mut Entry> {
    let mut all = known.values_mut().flatten();
    all.find(|one| one.shown.opened.id == *id)
}

impl Hub {
    /// Returns what clients hear about it.
    fn hear(&self, known: &mut Known, member: &Arc<Member>, heard: Heard) -> Vec<Update> {
        match heard {
            Heard::News(News::Opened {
                terminal: opened,
                title,
                preamble,
                has_written,
            }) => {
                let cwd = opened.cwd.clone();
                let shown = Shown {
                    opened,
                    title,
                    activity: None,
                };
                known.entry(cwd.clone()).or_default().push(Entry {
                    shown,
                    preamble,
                    watchers: vec![],
                    followers: vec![],
                    has_written,
                    member: Arc::clone(member),
                });
                vec![Update::Terminals { cwd }]
            }
            Heard::News(News::Exited(id, exit)) => {
                self.forget(known, &id, exit.code.map(i64::from))
            }
            Heard::News(news) => change(known, news),
            Heard::All(now) => {
                let ids: HashSet<_> = now.iter().map(|one| &one.listed.terminal.id).collect();
                let mut updates = self.forget_all_but(known, member, &ids);
                for one in now {
                    updates.extend(self.take_over(known, member, one));
                }
                updates
            }
            Heard::Lost => self.forget_all_but(known, member, &HashSet::new()),
        }
    }

    /// A terminal that was there before the daemon, or before its connection broke.
    fn take_over(&self, known: &mut Known, member: &Arc<Member>, one: OfWorker) -> Vec<Update> {
        let Listed {
            terminal,
            title,
            activity,
            preamble,
        } = one.listed;
        if let Some(token) = one.token {
            lock(&self.tokens).insert(terminal.id.clone(), token);
        }
        let cwd = terminal.cwd.clone();
        let shown = Shown {
            opened: terminal,
            title,
            activity,
        };
        let after = shown.standing();
        let workspace = shown.opened.workspace.clone();
        let before = if let Some(entry) = find(known, &shown.opened.id) {
            let before = entry.shown.standing();
            // What the terminal wrote in between is only on its screen.
            entry
                .watchers
                .retain(|(_, watcher)| watcher.send(Event::Again(preamble.clone())).is_ok());
            (entry.shown, entry.preamble) = (shown, preamble);
            before
        } else {
            known.entry(cwd.clone()).or_default().push(Entry {
                shown,
                preamble,
                watchers: vec![],
                followers: vec![],
                has_written: true,
                member: Arc::clone(member),
            });
            None
        };
        let mut updates = vec![Update::Terminals { cwd }];
        if before != after {
            updates.push(Update::Workspace(workspace));
        }
        updates
    }

    fn forget_all_but(
        &self,
        known: &mut Known,
        member: &Arc<Member>,
        stay: &HashSet<&Id>,
    ) -> Vec<Update> {
        let own = known.values().flatten();
        let own = own.filter(|one| Arc::ptr_eq(&one.member, member));
        let own = own.map(|one| one.shown.opened.id.clone());
        let gone: Vec<_> = own.filter(|id| !stay.contains(id)).collect();
        let gone = gone.iter().flat_map(|id| self.forget(known, id, None));
        gone.collect()
    }

    fn forget(&self, known: &mut Known, id: &Id, code: Option<i64>) -> Vec<Update> {
        lock(&self.tokens).remove(id);
        let Some(shown) = find(known, id).map(|entry| entry.shown.clone()) else {
            return vec![];
        };
        let mut updates = vec![];
        if shown.activity.and_then(standing).is_some() {
            updates.push(Update::Workspace(shown.opened.workspace));
        }
        let cwd = shown.opened.cwd;
        let entries = known.entry(cwd.clone()).or_default();
        for entry in entries.extract_if(.., |one| one.shown.opened.id == *id) {
            for (_, watcher) in entry.watchers {
                let _ = watcher.send(Event::Ended);
            }
            for mut follower in entry.followers {
                follower(Happened::Ended(code));
            }
        }
        if entries.is_empty() {
            known.shift_remove(&cwd);
        }
        updates.push(Update::Terminals { cwd });
        updates
    }
}

/// Something about a terminal that stays.
fn change(known: &mut Known, news: News) -> Vec<Update> {
    match news {
        News::Output {
            terminal,
            text,
            revision,
            preamble,
        } => {
            let Some(entry) = find(known, &terminal) else {
                return vec![];
            };
            entry.preamble = preamble;
            entry.has_written = true;
            let text: Arc<str> = text.into();
            entry.watchers.retain(|(_, watcher)| {
                let output = Event::Output(Arc::clone(&text), revision);
                watcher.send(output).is_ok()
            });
            vec![]
        }
        News::Title(id, title) => {
            let Some(entry) = find(known, &id) else {
                return vec![];
            };
            entry.shown.title = title;
            let cwd = entry.shown.opened.cwd.clone();
            vec![Update::Terminals { cwd }]
        }
        News::Activity {
            terminal,
            before,
            now,
        } => {
            let Some(entry) = find(known, &terminal) else {
                return vec![];
            };
            entry.shown.activity = now;
            let opened = entry.shown.opened.clone();
            let mut updates = vec![];
            if let Some(Working::No(Some(reason))) = now.map(|now| now.working) {
                updates.push(Update::TerminalNotice(Box::new(TerminalNotice {
                    terminal: opened.clone(),
                    reason,
                    notifies: OnceLock::new(),
                })));
            }
            updates.push(Update::Terminals { cwd: opened.cwd });
            if before.and_then(standing) != now.and_then(standing) {
                updates.push(Update::Workspace(opened.workspace));
            }
            updates
        }
        News::CommandFinished(id, code) => {
            if let Some(entry) = find(known, &id) {
                let ended = Happened::CommandEnded(code);
                entry.followers.retain_mut(|follower| follower(ended));
            }
            vec![]
        }
        News::Opened { .. } | News::Exited(..) => vec![],
    }
}
