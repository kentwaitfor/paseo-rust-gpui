//! How far a new worktree is with preparing itself, command by command.

use std::collections::HashSet;

use paseo_protocol::{
    CreationSnapshotWorkspaceSetupStatus as KnownStatus,
    WorkspaceSetupProgressMessagePayload as Progress,
    WorkspaceSetupProgressMessagePayloadStatus as ProgressStatus, WorkspaceSetupSnapshot as Told,
    WorkspaceSetupSnapshotDetailCommandsItem as ToldCommand,
    WorkspaceSetupSnapshotDetailCommandsItemStatus as ToldState,
    WorkspaceSetupSnapshotStatus as ToldStatus,
};

/// What a daemon said about it last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeSetup {
    pub status: Status,
    pub commands: Vec<Command>,
    pub problem: Option<String>,
    /// The other repository that a blocked setup comes from.
    pub repository: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Running,
    Completed,
    Failed,
    /// Somebody has to look at it first.
    Blocked,
}

impl Status {
    /// `None` counts as no status yet.
    pub const fn label(status: Option<Self>) -> &'static str {
        match status {
            Some(Self::Running) => "Running",
            Some(Self::Completed) => "Completed",
            Some(Self::Failed) => "Failed",
            Some(Self::Blocked) => "Blocked",
            None => "Waiting for setup output",
        }
    }

    /// What its tab says when the mouse is over it.
    pub const fn title(status: Option<Self>) -> &'static str {
        match status {
            Some(Self::Completed) => "Setup completed",
            Some(Self::Failed) => "Setup failed",
            Some(Self::Blocked) => "Setup blocked",
            Some(Self::Running) | None => "Workspace setup",
        }
    }
}

impl From<KnownStatus> for Status {
    fn from(status: KnownStatus) -> Self {
        match status {
            KnownStatus::Running => Self::Running,
            KnownStatus::Completed => Self::Completed,
            KnownStatus::Failed => Self::Failed,
            KnownStatus::Blocked => Self::Blocked,
        }
    }
}

/// Tells a command from the others of a setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Number(pub i64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub number: Number,
    pub text: String,
    pub state: CommandState,
    /// Such as "2m 5s".
    pub duration: Option<String>,
    /// What it printed, as a terminal would leave it. `None` if there is nothing to read.
    pub output: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandState {
    Running,
    Completed,
    Failed,
}

/// What there is to see of a setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown<'a> {
    Waiting,
    /// It comes from this other repository, and was not run.
    Blocked(&'a str),
    /// It is done, and there was nothing to do.
    Nothing,
    Commands(&'a WorktreeSetup),
}

/// What counts as space in the original.
fn is_space(letter: char) -> bool {
    letter == '\u{feff}' || letter.is_whitespace() && letter != '\u{85}'
}

/// Each line as it is after the last time that a program went back to its start. As in Paseo, nothing is left of a line
/// that ends with that, as those of some programs for Windows do.
fn overwritten(output: &str) -> String {
    let lines = output.split('\n');
    let lines = lines.map(|line| line.rsplit('\r').next().unwrap_or_default());
    lines.collect::<Vec<_>>().join("\n")
}

fn duration(milliseconds: f64) -> String {
    if milliseconds < 1000. {
        return format!("{milliseconds}ms");
    }
    let seconds = (milliseconds / 1000.).floor();
    if seconds < 60. {
        return format!("{seconds}s");
    }
    format!("{}m {}s", (seconds / 60.).floor(), seconds % 60.)
}

impl From<&ToldCommand> for Command {
    fn from(told: &ToldCommand) -> Self {
        let output = told.log.as_deref().unwrap_or_default();
        Self {
            number: Number(told.index),
            text: told.command.clone(),
            state: match told.status {
                ToldState::Running => CommandState::Running,
                ToldState::Completed => CommandState::Completed,
                ToldState::Failed => CommandState::Failed,
            },
            duration: told.duration_ms.as_ref().map(|time| duration(time.0)),
            output: (!output.chars().all(is_space)).then(|| overwritten(output)),
        }
    }
}

impl From<&Told> for WorktreeSetup {
    fn from(told: &Told) -> Self {
        let source = told.blocked_source.as_ref();
        Self {
            status: match told.status {
                ToldStatus::Running => Status::Running,
                ToldStatus::Completed => Status::Completed,
                ToldStatus::Failed => Status::Failed,
                ToldStatus::Blocked => Status::Blocked,
            },
            commands: told.detail.commands.iter().map(Command::from).collect(),
            problem: told.error.clone().filter(|problem| !problem.is_empty()),
            repository: source.map(|source| source.head_repository.clone()),
        }
    }
}

impl From<&Progress> for WorktreeSetup {
    fn from(told: &Progress) -> Self {
        let source = told.blocked_source.as_ref();
        Self {
            status: match told.status {
                ProgressStatus::Running => Status::Running,
                ProgressStatus::Completed => Status::Completed,
                ProgressStatus::Failed => Status::Failed,
                ProgressStatus::Blocked => Status::Blocked,
            },
            commands: told.detail.commands.iter().map(Command::from).collect(),
            problem: told.error.clone().filter(|problem| !problem.is_empty()),
            repository: source.map(|source| source.head_repository.clone()),
        }
    }
}

impl WorktreeSetup {
    /// What to show if this was said, or nothing yet.
    pub fn shown(said: Option<&Self>) -> Shown<'_> {
        let Some(setup) = said else {
            return Shown::Waiting;
        };
        match (setup.status, &setup.repository) {
            (Status::Blocked, Some(repository)) => Shown::Blocked(repository),
            (Status::Running, _) if setup.commands.is_empty() => Shown::Waiting,
            (Status::Completed, _) if setup.commands.is_empty() => Shown::Nothing,
            _ => Shown::Commands(setup),
        }
    }

    /// What went wrong with this command.
    pub fn problem_of(&self, command: &Command) -> Option<&str> {
        let has_failed = command.state == CommandState::Failed;
        self.problem.as_deref().filter(|_| has_failed)
    }

    /// What went wrong with none of the commands.
    pub fn own_problem(&self) -> Option<&str> {
        let is_of_command = |command: &Command| command.state == CommandState::Failed;
        let is_own = !self.commands.iter().any(is_of_command);
        self.problem.as_deref().filter(|_| is_own)
    }

    /// The command that shows its output by itself: the one that runs, or the last one.
    fn current(&self) -> Option<Number> {
        let runs = |command: &&Command| command.state == CommandState::Running;
        let running = self.commands.iter().find(runs);
        running.or(self.commands.last()).map(|one| one.number)
    }
}

/// Of which commands the user opened and closed the output.
#[derive(Debug, Clone, Default)]
pub struct Opened {
    opened: HashSet<Number>,
    closed: HashSet<Number>,
}

impl Opened {
    fn opens_itself(&self, setup: &WorktreeSetup, command: &Command) -> bool {
        setup.current() == Some(command.number) && !self.closed.contains(&command.number)
    }

    pub fn has(&self, setup: &WorktreeSetup, command: &Command) -> bool {
        self.opened.contains(&command.number) || self.opens_itself(setup, command)
    }

    /// Opens or closes it. One that runs and printed nothing stays as it is.
    pub fn toggle(&mut self, setup: &WorktreeSetup, command: &Command) {
        if command.state == CommandState::Running && command.output.is_none() {
            return;
        }
        let number = command.number;
        let opens_itself = self.opens_itself(setup, command);
        if self.opened.remove(&number) || opens_itself {
            if opens_itself {
                self.closed.insert(number);
            }
        } else {
            self.opened.insert(number);
            self.closed.remove(&number);
        }
    }
}
