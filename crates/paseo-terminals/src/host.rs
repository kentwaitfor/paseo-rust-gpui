//! All terminals of one process.

use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use paseo_screen::{Palette, Size};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::activity::{Activity, Reported};
use crate::command;
use crate::environment::{self, Environment, Start};
use crate::exit::Exit;
use crate::pty::Pty;
use crate::starter::Starter;
use crate::terminal::{Cut, Id, Lines, Opened, Revision, Terminal};
use crate::title;
use crate::wire::{PaletteForm, SizeForm};

/// Lets a shell show its prompt before anybody types.
const PROMPT: Duration = Duration::from_millis(50);

/// A terminal to open.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: Id,
    /// A whole path.
    pub cwd: String,
    pub workspace: String,
    /// Otherwise it gets a number.
    pub name: Option<String>,
    /// The program can change the title of a terminal without one.
    pub title: Option<String>,
    /// A program with its arguments, instead of the shell.
    pub command: Option<(String, Vec<String>)>,
    /// What this terminal gets on top of [`Start`].
    pub environment: Environment,
    pub start: Start,
    #[serde(with = "SizeForm")]
    pub size: Size,
    #[serde(with = "PaletteForm")]
    pub palette: Palette,
}

/// Hears what happens to the terminals, in order. A terminal waits while this runs, so this must be
/// quick, and it must not use the [`Host`].
pub(crate) type Listener = Arc<dyn Fn(News) + Send + Sync>;

/// What happens to the terminals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum News {
    Opened {
        terminal: Opened,
        title: Option<String>,
        /// Brings the keyboard of a client that joins now up to date.
        preamble: String,
        /// The program has written something, which was not told as [`News::Output`].
        #[serde(default)]
        has_written: bool,
    },
    Output {
        terminal: Id,
        text: String,
        revision: Revision,
        preamble: String,
    },
    Title(Id, Option<String>),
    Activity {
        terminal: Id,
        before: Option<Activity>,
        now: Option<Activity>,
    },
    /// A command in the shell, with its exit code if the shell told it.
    CommandFinished(Id, Option<i64>),
    /// The terminal is gone.
    Exited(Id, Exit),
}

/// A terminal as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    pub terminal: Opened,
    pub title: Option<String>,
    pub activity: Option<Activity>,
    pub preamble: String,
}

#[derive(Debug, thiserror::Error)]
pub enum CannotStart {
    #[error("{0}: command not found")]
    NotFound(String),
    #[error(transparent)]
    System(#[from] std::io::Error),
}

pub struct Host {
    starter: Starter,
    listener: Listener,
    /// With those that are closed while their programs still end.
    terminals: Arc<Mutex<Vec<Arc<Terminal>>>>,
}

type Terminals = Vec<Arc<Terminal>>;

/// A terminal that nobody has heard of yet. Its program runs already.
pub struct Started(Arc<Terminal>);

impl Started {
    pub fn opened(&self) -> &Opened {
        &self.0.opened
    }

    /// Ends the program, which has these times for it as in [`Host::end`].
    pub async fn end(self, limit: Duration, limit_of_force: Duration) {
        self.0.end(limit, limit_of_force).await;
    }
}

impl Host {
    pub fn new(starter: Starter, listener: impl Fn(News) + Send + Sync + 'static) -> Self {
        Self {
            starter,
            listener: Arc::new(listener),
            terminals: Arc::default(),
        }
    }

    /// Starts the program of a terminal. [`Self::announce`] has to follow.
    pub async fn start(&self, request: Request) -> Result<Started, CannotStart> {
        // Two that start together would get the same number. The daemon starts one after the other.
        let number = {
            let same_place = |one: &&Arc<Terminal>| one.opened.cwd == request.cwd;
            let terminals = lock(&self.terminals);
            let open = terminals.iter().filter(|one| !one.is_closed());
            open.filter(same_place).count() + 1
        };
        let (program, arguments) = match &request.command {
            Some((program, arguments)) => (program.as_str(), arguments.as_slice()),
            None => (request.start.shell(), &[][..]),
        };
        let environment =
            request
                .start
                .environment(&request.environment, request.palette.scheme(), &request.cwd);
        let environment = crate::zsh::integrate(program, environment)?;
        let path = environment::path_of(&environment);
        let cwd = Path::new(&request.cwd);
        if request.command.is_some() && !command::is_there(program, cwd, path) {
            return Err(CannotStart::NotFound(program.to_owned()));
        }

        let (pty, device) = Pty::open(request.size)?;
        let child = Command::new(&self.starter.program)
            .args(&self.starter.arguments)
            .arg(&request.cwd)
            .arg(program)
            .args(arguments)
            .env_clear()
            .envs(&environment)
            .stdin(device.try_clone()?)
            .stdout(device.try_clone()?)
            .stderr(Stdio::from(device))
            .spawn()?;
        let process = child.id().unwrap_or_default();
        let chosen = request.title.as_deref().and_then(title::chosen);
        let of_command = || {
            let words = [&[program.to_owned()], arguments].concat();
            title::of_command(&words.join(" "))
        };
        let title = match chosen {
            Some(title) => (Some(title.to_owned()), true),
            None => (request.command.as_ref().and_then(|_| of_command()), false),
        };
        let opened = Opened {
            id: request.id,
            name: request.name.unwrap_or_else(|| format!("Terminal {number}")),
            cwd: request.cwd,
            workspace: request.workspace,
            created: SystemTime::now(),
            process,
        };
        let (terminal, running) =
            Terminal::new(opened, pty, child, request.size, request.palette, title);
        let terminal = Arc::new(terminal);
        let (terminals, running_terminal) = (Arc::clone(&self.terminals), Arc::clone(&terminal));
        tokio::spawn(async move {
            running_terminal.run(running).await;
            lock(&terminals).retain(|one| !Arc::ptr_eq(one, &running_terminal));
        });
        tokio::time::sleep(PROMPT).await;
        Ok(Started(terminal))
    }

    /// Returns the terminal and its title. It can be gone again, if its program ended at once.
    pub fn announce(&self, Started(terminal): Started) -> (Opened, Option<String>) {
        let mut terminals = lock(&self.terminals);
        let title = terminal.announce(Arc::clone(&self.listener));
        let opened = terminal.opened.clone();
        if !terminal.has_ended() {
            terminals.push(terminal);
        }
        (opened, title)
    }

    /// In the order in which they were announced.
    pub fn all(&self) -> Vec<Listed> {
        let terminals = lock(&self.terminals).clone();
        terminals.iter().filter_map(|one| one.listed()).collect()
    }

    /// Whether no program runs any more, not even that of a closed terminal.
    pub fn is_empty(&self) -> bool {
        lock(&self.terminals).is_empty()
    }

    fn find(&self, id: &Id) -> Option<Arc<Terminal>> {
        let terminals = lock(&self.terminals);
        let mut open = terminals.iter().filter(|one| !one.is_closed());
        open.find(|one| one.opened.id == *id).cloned()
    }

    /// Nothing happens if there is no such terminal. The same goes for what follows.
    pub fn input(&self, id: &Id, text: &str) {
        self.on(id, |terminal| terminal.input(text));
    }

    pub fn resize(&self, id: &Id, size: Size) {
        self.on(id, |terminal| terminal.resize(size));
    }

    pub fn set_palette(&self, id: &Id, palette: Palette) {
        self.on(id, |terminal| terminal.set_palette(palette));
    }

    /// `false` if there is no such terminal.
    pub fn choose_title(&self, id: &Id, title: &str) -> bool {
        self.on(id, |terminal| terminal.choose_title(title))
            .is_some()
    }

    /// `false` if there is no such terminal.
    pub fn report(&self, id: &Id, reported: Reported) -> bool {
        self.on(id, |terminal| terminal.report(reported)).is_some()
    }

    /// Whether there was anything that the user had not seen.
    pub fn clear_attention(&self, id: &Id) -> bool {
        self.on(id, Terminal::clear_attention).unwrap_or(false)
    }

    /// The screen, with at most this many lines of the history.
    pub fn cut(&self, id: &Id, history: Option<usize>) -> Option<Cut> {
        self.on(id, |terminal| terminal.cut(history))
    }

    /// The lines from `start` to `end`, with both of them. Negative numbers count from the end.
    pub fn lines(&self, id: &Id, start: Option<i64>, end: Option<i64>) -> Option<Lines> {
        self.on(id, |terminal| terminal.lines(start, end))
    }

    /// Whether there is any text on the screen or in the history.
    pub fn has_output(&self, id: &Id) -> bool {
        self.on(id, Terminal::has_output).unwrap_or(false)
    }

    /// Closes a terminal at once and asks its program to end.
    pub fn kill(&self, id: &Id) {
        self.on(id, Terminal::kill);
    }

    /// Closes a terminal when its program has ended, which it has to do within these times: by
    /// itself, and then by force.
    pub async fn end(&self, id: &Id, limit: Duration, limit_of_force: Duration) {
        if let Some(terminal) = self.find(id) {
            terminal.end(limit, limit_of_force).await;
        }
    }

    fn on<T>(&self, id: &Id, act: impl FnOnce(&Terminal) -> T) -> Option<T> {
        self.find(id).map(|terminal| act(&terminal))
    }
}

fn lock(terminals: &Mutex<Terminals>) -> MutexGuard<'_, Terminals> {
    terminals.lock().unwrap_or_else(PoisonError::into_inner)
}
