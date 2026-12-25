//! The terminals of this daemon, and the clients that watch what they show.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use futures_util::future::join_all;
use indexmap::IndexMap;
use paseo_core::agents::Standing;
use paseo_core::suggestions::holds;
use paseo_screen::{Palette, Size};
use paseo_terminals::{
    Activity, Attention, CannotStart, Cut, Environment, Host, Id, Lines, News, Opened, Reported,
    Request, Revision, Start, Starter, Working,
};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::updates::{TerminalNotice, Update, Updates};

mod places;

pub use places::{Place, Places, is_within};

/// How long a program has to end by itself, and then by force.
const PATIENCE: Duration = Duration::from_secs(2);
const PATIENCE_WITH_FORCE: Duration = Duration::from_secs(1);
/// The same for a workspace that is put away.
const PATIENCE_FOR_WORKSPACE: Duration = Duration::from_millis(1500);

const DEFAULT_SIZE: Size = Size::new(80, 24);

/// A terminal to open.
pub struct Wish {
    /// A whole path.
    pub cwd: String,
    pub workspace: String,
    pub name: Option<String>,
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

struct Entry {
    shown: Shown,
    /// Brings the keyboard of a client that joins now up to date.
    preamble: String,
    /// By the session of the client.
    watchers: Vec<(String, mpsc::UnboundedSender<Event>)>,
}

/// By their folders, in the order in which these got their first terminal.
type Known = IndexMap<String, Vec<Entry>>;

/// The connections that a terminal follows.
#[derive(Default)]
struct Owners {
    size: Option<Uuid>,
    palette: Option<Uuid>,
}

pub struct Terminals {
    host: Host,
    start: Start,
    known: Arc<Mutex<Known>>,
    /// Held while a terminal changes, so that it ends up as its last owner wants it.
    owners: Mutex<HashMap<Id, Owners>>,
    /// What the programs in each terminal show to report what they do.
    tokens: Arc<Mutex<HashMap<Id, String>>>,
    /// Where they report it.
    reports: Option<String>,
}

impl Terminals {
    /// `reports` is the address where programs report what they do.
    pub fn new(
        starter: Starter,
        start: Start,
        reports: Option<String>,
        updates: Arc<Updates>,
    ) -> Self {
        let known = Arc::<Mutex<Known>>::default();
        let tokens = Arc::<Mutex<HashMap<Id, String>>>::default();
        let (hearing, forgetting) = (Arc::clone(&known), Arc::clone(&tokens));
        let host = Host::new(starter, move |news| {
            if let News::Exited(id, _) = &news {
                lock(&forgetting).remove(id);
            }
            // The terminal waits for this, so clients hear everything in the right order.
            let mut known = lock(&hearing);
            for update in hear(&mut known, news) {
                updates.publish(update);
            }
        });
        Self {
            host,
            start,
            known,
            owners: Mutex::default(),
            tokens,
            reports,
        }
    }

    /// Opens a terminal for a client on the connection `by`.
    pub async fn open(&self, wish: Wish, by: Uuid) -> Result<Shown, CannotStart> {
        let id = Uuid::new_v4().to_string();
        let token = BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let mut environment = Environment::from([
            ("PASEO_TERMINAL_ID".into(), id.clone()),
            ("PASEO_WORKSPACE_ID".into(), wish.workspace.clone()),
            ("PASEO_ACTIVITY_TOKEN".into(), token.clone()),
        ]);
        if let Some(reports) = &self.reports {
            environment.insert("PASEO_TERMINAL_ACTIVITY_URL".into(), reports.clone());
        }
        let id = Id::new(&id);
        lock(&self.tokens).insert(id.clone(), token);
        let request = Request {
            id: id.clone(),
            cwd: wish.cwd,
            workspace: wish.workspace,
            name: wish.name,
            title: None,
            command: wish.command,
            environment,
            start: self.start.clone(),
            size: wish.size.unwrap_or(DEFAULT_SIZE),
            palette: wish.palette.unwrap_or_default(),
        };
        let opened = self.host.open(request).await;
        let (opened, title) = opened.inspect_err(|_| {
            lock(&self.tokens).remove(&id);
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
        self.host.input(id, text);
    }

    pub fn resize(&self, id: &Id, size: Size, intent: Intent, by: Uuid) {
        self.follow(
            id,
            intent,
            by,
            |owners| &mut owners.size,
            || {
                self.host.resize(id, size);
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
                self.host.set_palette(id, palette);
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
    pub fn rename(&self, id: &Id, title: &str) -> bool {
        self.host.choose_title(id, title)
    }

    /// A program in the terminal says what it does. `false` without the right token.
    pub fn report(&self, id: &Id, token: &str, reported: Reported) -> bool {
        let is_right = lock(&self.tokens).get(id).is_some_and(|own| own == token);
        is_right && self.host.report(id, reported)
    }

    /// The user looks at the terminal.
    pub fn seen(&self, id: &Id) {
        self.host.clear_attention(id);
    }

    /// The user has seen what finished in this workspace. Open questions stay.
    pub fn seen_in(&self, workspace: &str) {
        let of_workspace = |one: &Shown| one.opened.workspace == workspace;
        let finished = Working::No(Some(Attention::Finished));
        for one in self.all().iter().filter(|one| of_workspace(one)) {
            if one.activity.is_some_and(|now| now.working == finished) {
                self.seen(&one.opened.id);
            }
        }
    }

    /// The lines from `start` to `end`, with both of them. Negative numbers count from the end.
    pub fn lines(&self, id: &Id, start: Option<i64>, end: Option<i64>) -> Lines {
        self.host.lines(id, start, end).unwrap_or_default()
    }

    /// The screen, with at most this many lines of the history. `None` if the terminal is gone.
    pub fn cut(&self, id: &Id, history: Option<usize>) -> Option<Cut> {
        self.host.cut(id, history)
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

    /// Asks a terminal's program to end and takes the terminal away at once.
    pub fn kill(&self, id: &Id) {
        self.host.kill(id);
        self.owners().remove(id);
    }

    /// Returns when the terminal's program has ended. The session that asks sees it end at once.
    pub async fn end(&self, id: &Id, session: &str) {
        self.end_within(id, session, PATIENCE_WITH_FORCE).await;
    }

    /// Ends the terminals of a workspace.
    pub async fn end_all_of(&self, workspace: &str, session: &str) {
        let all = self.all().into_iter().map(|one| one.opened);
        let own: Vec<_> = all.filter(|one| one.workspace == workspace).collect();
        let ends = own
            .iter()
            .map(|one| self.end_within(&one.id, session, PATIENCE_FOR_WORKSPACE));
        join_all(ends).await;
    }

    async fn end_within(&self, id: &Id, session: &str, with_force: Duration) {
        if let Some(entry) = find(&mut self.known(), id) {
            for (_, watcher) in entry.watchers.extract_if(.., |(of, _)| of == session) {
                let _ = watcher.send(Event::Ended);
            }
        }
        self.host.end(id, PATIENCE, with_force).await;
        self.owners().remove(id);
    }

    /// Ends all terminals, because the daemon ends.
    pub async fn close(&self) {
        let all: Vec<_> = self.all().into_iter().map(|one| one.opened.id).collect();
        let ends = all
            .iter()
            .map(|id| self.host.end(id, PATIENCE, PATIENCE_WITH_FORCE));
        join_all(ends).await;
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        lock(&self.known)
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

/// Returns what clients hear about it.
fn hear(known: &mut Known, news: News) -> Vec<Update> {
    match news {
        News::Opened {
            terminal: opened,
            title,
            preamble,
        } => {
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
            });
            vec![Update::Terminals { cwd }]
        }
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
        News::CommandFinished(..) => vec![],
        News::Exited(id, _) => {
            let Some(shown) = find(known, &id).map(|entry| entry.shown.clone()) else {
                return vec![];
            };
            let mut updates = vec![];
            if shown.activity.and_then(standing).is_some() {
                updates.push(Update::Workspace(shown.opened.workspace));
            }
            let cwd = shown.opened.cwd;
            let entries = known.entry(cwd.clone()).or_default();
            for entry in entries.extract_if(.., |one| one.shown.opened.id == id) {
                for (_, watcher) in entry.watchers {
                    let _ = watcher.send(Event::Ended);
                }
            }
            if entries.is_empty() {
                known.shift_remove(&cwd);
            }
            updates.push(Update::Terminals { cwd });
            updates
        }
    }
}
