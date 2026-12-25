//! What there is to see, and which entry the keys are on.

use std::borrow::Cow;
use std::ops::Range;
use std::time::Duration;

use crate::commands::{Command, Own, Place, Provided, Source};

/// Commands that come sooner are shown at once, without a word about loading before.
pub const REVEAL: Duration = Duration::from_millis(300);
/// After the last letter of a file's name, before the daemon looks for it.
pub const SEARCH_DELAY: Duration = Duration::from_millis(180);

/// What the picture before an entry says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Command,
    Skill,
    Archive,
    NewDraft,
    File,
    Folder,
}

/// What choosing an entry does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// Runs at once. Where that is not possible, its name is written like that of any command.
    Own(Own),
    /// Writes this command, see [`Slash::complete`](crate::Slash::complete).
    Command(String),
    /// Writes the path of this file, see [`Mention::complete`](crate::Mention::complete).
    File(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub pick: Pick,
    pub sign: Sign,
    pub label: String,
    /// The letters that were typed, in bytes of the label.
    pub marks: Vec<Range<usize>>,
    /// What to write after a command. A narrow window has no room for it.
    pub hint: String,
    pub description: String,
    /// Where it comes from, if that is not simply the provider.
    pub tag: Option<&'static str>,
}

/// In place of the entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Loading(String),
    Nothing(&'static str),
    Failed {
        title: String,
        reason: String,
        can_retry: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Menu {
    Status(Status),
    /// At least one, with the best one last.
    Entries(Vec<Entry>),
}

/// What an agent that does not exist yet still needs before it has commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    Project,
    Model,
}

/// The commands of the provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Commands<'a> {
    Loading {
        /// Whether the menu has been open for [`REVEAL`].
        is_revealed: bool,
    },
    Failed(&'a str),
    Ready(&'a [Provided]),
    Missing(Missing),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// From the folder of the agent.
    pub path: String,
    pub is_folder: bool,
}

/// What the daemon found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Files<'a> {
    /// For the first time. Later, the files that were found before stay until there are others.
    Searching,
    Failed(&'a str),
    /// With the best one first.
    Found(&'a [File]),
}

impl Menu {
    /// `provider` is its name. There is nothing to see while the commands may still come at once.
    pub fn of_commands(
        commands: Commands,
        place: Place,
        query: &str,
        provider: Option<&str>,
    ) -> Option<Self> {
        let of_provider = provider.map_or_else(String::new, |name| format!("{name} "));
        let (provided, nothing) = match commands {
            Commands::Loading { is_revealed } => {
                let status = Status::Loading(format!("Loading {of_provider}commands..."));
                return is_revealed.then_some(Self::Status(status));
            }
            Commands::Failed(reason) => {
                return Some(Self::Status(Status::Failed {
                    title: format!("Couldn't load {of_provider}commands"),
                    reason: reason.to_owned(),
                    can_retry: true,
                }));
            }
            Commands::Ready(provided) => (provided, "No commands found"),
            Commands::Missing(Missing::Project) => (&[][..], "Choose a project to see commands"),
            Commands::Missing(Missing::Model) => (&[][..], "Select a model to see commands"),
        };
        let matching = Command::matching(provided, place, query);
        Some(Self::of(matching.into_iter().map(Entry::from), nothing))
    }

    pub fn of_files(files: Files) -> Self {
        match files {
            Files::Searching => Self::Status(Status::Loading("Searching workspace...".into())),
            Files::Failed(reason) => Self::Status(Status::Failed {
                title: "Couldn't search files".into(),
                reason: reason.to_owned(),
                can_retry: false,
            }),
            Files::Found(files) => Self::of(
                files.iter().map(Entry::from),
                "No files or directories found",
            ),
        }
    }

    fn of(best_first: impl DoubleEndedIterator<Item = Entry>, nothing: &'static str) -> Self {
        let entries: Vec<_> = best_first.rev().collect();
        if entries.is_empty() {
            Self::Status(Status::Nothing(nothing))
        } else {
            Self::Entries(entries)
        }
    }

    /// Without any, the keys do what they always do.
    pub fn entries(&self) -> &[Entry] {
        match self {
            Self::Status(_) => &[],
            Self::Entries(entries) => entries,
        }
    }
}

/// Without lightning, which some providers put before their commands.
fn calm(text: &str) -> Cow<'_, str> {
    const LIGHTNING: [char; 2] = ['\u{26a1}', '\u{fe0f}'];
    if text.contains(LIGHTNING) {
        text.replace(LIGHTNING, "").trim().to_owned().into()
    } else {
        text.into()
    }
}

impl From<Command> for Entry {
    fn from(Command { source, marks }: Command) -> Self {
        let own = format!("/{}", source.name());
        let label = calm(&own).into_owned();
        // After the slash.
        let marks = marks.into_iter().map(|mark| mark.start + 1..mark.end + 1);
        let marks = marks.filter(|_| label == own).collect();
        match source {
            Source::Own(command) => Self {
                pick: Pick::Own(command),
                sign: match command {
                    Own::Exit => Sign::Archive,
                    Own::Clear => Sign::NewDraft,
                },
                label,
                marks,
                hint: String::new(),
                description: command.description().into(),
                tag: Some("Paseo"),
            },
            Source::Provider(command) => Self {
                sign: if command.is_skill {
                    Sign::Skill
                } else {
                    Sign::Command
                },
                label,
                marks,
                hint: calm(&command.hint).into_owned(),
                description: calm(&command.description).into_owned(),
                tag: command.is_skill.then_some("Skill"),
                pick: Pick::Command(command.name),
            },
        }
    }
}

impl From<&File> for Entry {
    fn from(file: &File) -> Self {
        Self {
            pick: Pick::File(file.path.clone()),
            sign: if file.is_folder {
                Sign::Folder
            } else {
                Sign::File
            },
            label: calm(&file.path).into_owned(),
            marks: vec![],
            hint: String::new(),
            description: String::new(),
            tag: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
}

/// The entry that the keys are on. It begins with the best one for each text that is typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chosen {
    query: Option<String>,
    at: Option<usize>,
}

impl Chosen {
    /// With `None` when the list closes.
    pub fn follow(&mut self, query: Option<&str>) {
        if self.query.as_deref() != query {
            self.query = query.map(str::to_owned);
            self.at = None;
        }
    }

    /// Of so many entries.
    pub fn index(&self, count: usize) -> Option<usize> {
        let last = count.checked_sub(1)?;
        Some(self.at.filter(|at| *at <= last).unwrap_or(last))
    }

    /// Goes on at the other end after the last one.
    pub fn go(&mut self, key: Key, count: usize) {
        let step = match key {
            Key::Up => count.saturating_sub(1),
            Key::Down => 1,
        };
        self.at = self.index(count).map(|at| (at + step) % count);
    }
}
