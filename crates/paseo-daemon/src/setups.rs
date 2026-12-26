//! Prepares new worktrees with the commands of their projects, and remembers how that went.

use std::collections::{BTreeMap, HashMap};
use std::future::pending;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener};
use std::num::NonZeroU64;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::join_all;
use paseo_core::project_config;
use paseo_core::workspaces::Workspace;
use paseo_core::workspaces::setup::{Setup, Stage, Stream};
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until, timeout};
use uuid::Uuid;

use crate::adapters::git::{self, UnreadNote};
use crate::adapters::shell::{self, Heard};
use crate::adapters::starting;
use crate::project_configs::ProjectConfigs;
use crate::terminals::{FIRST_OUTPUT, Failed, Terminals, Wish};
use crate::updates::{Update, Updates};

/// How long clients wait for more output after some. Node.js reads what a busy command wrote about this often, so
/// Paseo's clients get as many messages. Reading is much faster here, and each message has all of the output again:
/// without a pause, a slow client gets so far behind that it is cut off.
const PAUSE: Duration = Duration::from_millis(15);
/// A client that takes longer to hear that the commands are done holds nothing up.
const TELLING: Duration = Duration::from_secs(1);

/// A setup as clients hear about it.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupNews {
    pub workspace: String,
    /// Later news have a higher number.
    pub number: u64,
    pub setup: Arc<Setup>,
}

/// How far the setup of each workspace came since the daemon started.
pub struct Setups {
    updates: Arc<Updates>,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    count: u64,
    /// By workspace.
    news: HashMap<String, SetupNews>,
    runs: HashMap<String, Run>,
}

/// A setup that somebody can stop.
struct Run {
    stop: watch::Sender<bool>,
    /// Closed once it is over.
    over: watch::Receiver<()>,
}

/// What a setup holds while it runs.
pub struct Turn {
    stop: watch::Receiver<bool>,
    _over: watch::Sender<()>,
}

impl Turn {
    fn is_stopped(&self) -> bool {
        *self.stop.borrow()
    }

    async fn stopped(&mut self) {
        if self.stop.wait_for(|stop| *stop).await.is_err() {
            // Another setup began, and nobody can stop this one any more.
            pending::<()>().await;
        }
    }
}

impl Setups {
    pub fn new(updates: Arc<Updates>) -> Self {
        Self {
            updates,
            known: Mutex::default(),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        // Every change is a single step, so what is inside is whole after a panic.
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn of(&self, workspace: &str) -> Option<SetupNews> {
        self.known().news.get(workspace).cloned()
    }

    /// What clients show beside a workspace.
    pub fn stage(&self, workspace: &Workspace) -> Option<Stage> {
        match self.known().news.get(&workspace.workspace_id) {
            Some(news) => news.setup.summary(),
            None => workspace.untrusted_source().map(|_| Stage::Blocked),
        }
    }

    /// Remembers how far a setup came, and tells everybody.
    pub fn show(&self, workspace: &str, setup: &Setup) {
        let (news, before) = {
            let mut known = self.known();
            known.count += 1;
            let news = SetupNews {
                workspace: workspace.to_owned(),
                number: known.count,
                setup: Arc::new(setup.clone()),
            };
            let before = known.news.insert(workspace.to_owned(), news.clone());
            (news, before)
        };
        if before.and_then(|before| before.setup.summary()) != setup.summary() {
            self.updates
                .publish(Update::Workspace(workspace.to_owned()));
        }
        self.updates.publish(Update::Setup(Box::new(news)));
    }

    /// The workspace was put away.
    pub fn forget(&self, workspace: &str) {
        self.known().news.remove(workspace);
    }

    /// Begins the setup of a workspace. It runs until what this returns is dropped.
    pub fn begin(&self, workspace: &str) -> Turn {
        let (stop, stopped) = watch::channel(false);
        let (held, over) = watch::channel(());
        let runs = &mut self.known().runs;
        runs.retain(|_, run| run.over.has_changed().is_ok());
        runs.insert(workspace.to_owned(), Run { stop, over });
        Turn {
            stop: stopped,
            _over: held,
        }
    }

    /// Stops the setup of a workspace, and returns when it is over.
    pub async fn stop(&self, workspace: &str) {
        let Some(mut run) = self.known().runs.remove(workspace) else {
            return;
        };
        run.stop.send_replace(true);
        // It sends nothing, so this ends when it drops its side.
        let _ = run.over.changed().await;
    }
}

/// Why the commands could not begin. The texts are Paseo's, because clients show them.
#[derive(Debug, thiserror::Error)]
enum NoPort {
    #[error(transparent)]
    Note(#[from] UnreadNote),
    #[error("Persisted worktree port {0} is already in use")]
    Taken(NonZeroU64),
    #[error("options.port should be >= 0 and < 65536. Received type number ({0}).")]
    TooHigh(NonZeroU64),
    #[error(transparent)]
    System(#[from] io::Error),
}

/// A port for the programs of a worktree. It stays the same as long as the worktree is there.
fn port(root: &str) -> Result<NonZeroU64, NoPort> {
    let kept = git::noted(root)?.and_then(|noted| noted.note.port());
    if let Some(port) = kept {
        let number = u16::try_from(port.get()).map_err(|_| NoPort::TooHigh(port))?;
        return match listen(number) {
            Ok(_) => Ok(port),
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => Err(NoPort::Taken(port)),
            Err(error) => Err(error.into()),
        };
    }
    let number = listen(0)?.local_addr()?.port();
    let free = NonZeroU64::new(number.into());
    let free = free.ok_or_else(|| io::Error::other("the system gave no port"))?;
    git::change_note(root, |note| Some(note.with_port(free)))?;
    Ok(free)
}

/// Listens on every address, as the programs of projects usually do.
fn listen(port: u16) -> io::Result<TcpListener> {
    // A program that starts at this moment would keep the port.
    let bind = |address: IpAddr| starting::alone(|| TcpListener::bind((address, port)));
    bind(Ipv6Addr::UNSPECIFIED.into()).or_else(|error| match error.kind() {
        io::ErrorKind::AddrInUse => Err(error),
        // Not every computer has these addresses.
        _ => bind(Ipv4Addr::UNSPECIFIED.into()),
    })
}

/// What prepares a worktree.
#[derive(Clone, Copy)]
pub struct Tools<'a> {
    pub setups: &'a Setups,
    pub configs: &'a ProjectConfigs,
    pub terminals: &'a Terminals,
}

/// The worktree that is prepared.
struct Work<'a> {
    tools: Tools<'a>,
    workspace: &'a Workspace,
    setup: Setup,
    turn: Turn,
}

/// Runs the commands of the project in a new worktree, and opens its terminals.
pub async fn run(tools: Tools<'_>, workspace: &Workspace, turn: Turn) {
    let mut work = Work {
        tools,
        workspace,
        setup: Setup::of(workspace),
        turn,
    };
    work.show();
    if let Err(why) = work.steps().await {
        tracing::error!(
            error = why,
            folder = work.setup.root,
            "a worktree was not prepared"
        );
        work.setup.fail(why);
        work.show();
    }
    let id = workspace.workspace_id.clone();
    tools.setups.updates.publish(Update::Workspace(id));
}

impl Work<'_> {
    fn show(&self) {
        let id = &self.workspace.workspace_id;
        self.tools.setups.show(id, &self.setup);
    }

    async fn steps(&mut self) -> Result<(), String> {
        let folder = &self.workspace.cwd;
        let lines = project_config::setup(&self.tools.configs.now(folder).await?);
        let variables = self.variables()?;
        let terminals = self.tools.terminals;
        terminals.remember_environment(folder, variables.clone());
        for line in &lines {
            if self.turn.is_stopped() {
                return Err(format!("Worktree setup canceled before: {line}"));
            }
            self.command(line, &variables).await?;
        }
        self.setup.complete();
        self.show();
        // Clients hear this also if the terminals then fail.
        let _ = timeout(TELLING, self.tools.setups.updates.told()).await;
        // The commands can have changed the file.
        let config = self.tools.configs.now(folder).await?;
        let wanted = project_config::terminals(&config).into_iter();
        let opened = wanted.map(async |(name, command)| {
            if let Err(error) = self.open(name, &command, &variables).await {
                tracing::warn!(%error, command, "a terminal of a new worktree did not open");
            }
        });
        join_all(opened).await;
        Ok(())
    }

    /// What the commands and all later terminals in the worktree know about it.
    fn variables(&self) -> Result<BTreeMap<String, String>, String> {
        let port = tokio::task::block_in_place(|| port(&self.setup.root));
        let port = port.map_err(|error| error.to_string())?;
        let repository = self.workspace.main_repo_root.as_ref();
        let repository = repository.unwrap_or(&self.workspace.cwd);
        let variables = [
            ("PASEO_SOURCE_CHECKOUT_PATH", repository.clone()),
            // The older name of the same.
            ("PASEO_ROOT_PATH", repository.clone()),
            ("PASEO_WORKTREE_PATH", self.setup.root.clone()),
            ("PASEO_BRANCH_NAME", self.setup.branch.clone()),
            ("PASEO_WORKTREE_PORT", port.to_string()),
        ];
        let variables = variables.into_iter();
        Ok(variables
            .map(|(name, value)| (name.to_owned(), value))
            .collect())
    }

    async fn command(
        &mut self,
        line: &str,
        variables: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        self.setup.begin(line, &self.workspace.cwd);
        self.show();
        let began = Instant::now();
        let mut running = match shell::start(line, &self.workspace.cwd, variables) {
            Ok(running) => running,
            Err(why) => {
                self.setup.write(Stream::Errors, &why);
                let ended = self.setup.end(None, began.elapsed());
                self.show();
                return ended;
            }
        };
        let mut next_time = began;
        let mut has_more = false;
        let code = loop {
            tokio::select! {
                heard = running.next() => match heard {
                    Heard::Wrote(stream, text) => {
                        self.setup.write(stream, &text);
                        has_more = true;
                    }
                    Heard::Ended(code) => break code,
                },
                () = self.turn.stopped() => {
                    running.stop().await;
                    break None;
                }
                () = sleep_until(next_time), if has_more => {
                    self.show();
                    has_more = false;
                    next_time = Instant::now() + PAUSE;
                }
            }
        };
        let ended = self.setup.end(code, running.took());
        self.show();
        ended
    }

    /// Opens a terminal of the project and types its command.
    async fn open(
        &self,
        name: Option<String>,
        command: &str,
        variables: &BTreeMap<String, String>,
    ) -> Result<(), Failed> {
        let terminals = self.tools.terminals;
        let wish = Wish {
            cwd: self.workspace.cwd.clone(),
            workspace: self.workspace.workspace_id.clone(),
            name,
            title: None,
            environment: variables.clone(),
            command: None,
            palette: None,
            size: None,
        };
        // No client owns its colors.
        let terminal = terminals.open(wish, Uuid::nil()).await?.opened.id;
        terminals.first_output(&terminal, FIRST_OUTPUT).await;
        terminals.input(&terminal, &format!("{command}\r"));
        Ok(())
    }
}
