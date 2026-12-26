//! What the user typed after the name of a command.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use super::failure::Failure;
use crate::config::Places;
use crate::lifecycle::TerminalFate;

const START_LIMIT: Duration = Duration::from_secs(600);
const STOP_LIMIT: Duration = Duration::from_secs(15);
const KILL_LIMIT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Name {
    Start,
    Stop,
    Restart,
    Status,
}

impl Name {
    const ALL: [Self; 4] = [Self::Start, Self::Status, Self::Stop, Self::Restart];

    pub fn find(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|name| name.as_str() == text)
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Status => "status",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::Start => "Start the daemon in the background, with the settings of config.json",
            Self::Stop => "Stop the daemon",
            Self::Restart => "Restart the daemon's worker and keep its supervisor",
            Self::Status => "Show the daemon and its address",
        }
    }

    fn own_options(self) -> &'static [Known] {
        match self {
            Self::Start => &FOR_START,
            Self::Stop => &FOR_STOP,
            Self::Restart => &FOR_RESTART,
            Self::Status => &[],
        }
    }
}

struct Known {
    name: &'static str,
    short: Option<&'static str>,
    /// What stands for the value in texts, if the option has one.
    value: Option<&'static str>,
    about: &'static str,
}

impl Known {
    const fn flag(name: &'static str, about: &'static str) -> Self {
        Self {
            name,
            short: None,
            value: None,
            about,
        }
    }

    const fn valued(name: &'static str, about: &'static str) -> Self {
        Self {
            value: Some("<seconds>"),
            ..Self::flag(name, about)
        }
    }

    fn term(&self) -> String {
        let short = self.short.map(|short| format!("{short}, "));
        let value = self.value.map(|value| format!(" {value}"));
        let (short, value) = (short.unwrap_or_default(), value.unwrap_or_default());
        format!("{short}{}{value}", self.name)
    }
}

const FOR_START: [Known; 1] = [Known::valued(
    "--timeout",
    "Readiness deadline (default: 600)",
)];

const FOR_STOP: [Known; 4] = [
    Known::valued("--timeout", "Graceful exit deadline (default: 15)"),
    Known::flag("--force", "Permit forced local process cleanup"),
    Known::flag(
        "--keep-terminals",
        "Leave terminals running; the next daemon started for this home takes them back",
    ),
    Known::valued("--kill-timeout", "Forced exit deadline (default: 3)"),
];

const FOR_RESTART: [Known; 2] = [
    Known::valued("--timeout", "Replacement readiness deadline (default: 600)"),
    Known::flag(
        "--kill-terminals",
        "Close every terminal instead of keeping them across the restart",
    ),
];

const FOR_ALL: [Known; 6] = [
    Known {
        value: Some("<path>"),
        ..Known::flag("--home", "Data folder of the daemon (default: ~/.paseo-rs)")
    },
    Known::flag("--json", "Output in JSON format"),
    Known {
        short: Some("-o"),
        value: Some("<format>"),
        ..Known::flag(
            "--format",
            "Output format: table, json (default: \"table\")",
        )
    },
    Known {
        short: Some("-q"),
        ..Known::flag("--quiet", "Minimal output")
    },
    Known::flag("--no-color", "Disable colored output"),
    Known {
        short: Some("-h"),
        ..Known::flag("--help", "Display help for command")
    },
];

/// Known, but not in the help.
const SILENT: [Known; 2] = [
    Known {
        value: Some("<host>"),
        ..Known::flag(HOST, "")
    },
    // There are no tables.
    Known::flag("--no-headers", ""),
];
const HOST: &str = "--host";

/// Paseo's old options for a start, with the setting that took their place.
const REMOVED: [(&str, bool, Option<&str>); 12] = [
    ("--port", true, Some("daemon.listen")),
    ("--listen", true, Some("daemon.listen")),
    ("--relay", false, Some("daemon.relay.enabled")),
    ("--no-relay", false, Some("daemon.relay.enabled")),
    ("--relay-use-tls", false, Some("daemon.relay.useTls")),
    ("--no-mcp", false, Some("daemon.mcp.enabled")),
    (
        "--no-inject-mcp",
        false,
        Some("daemon.mcp.injectIntoAgents"),
    ),
    ("--web-ui", false, Some("features.webUi.enabled")),
    ("--no-web-ui", false, Some("features.webUi.enabled")),
    ("--hostnames", true, Some("daemon.hostnames")),
    ("--allowed-hosts", true, Some("daemon.hostnames")),
    ("--foreground", false, None),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output {
    pub format: Format,
    pub quiet: bool,
    pub color: bool,
}

/// How a daemon is stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Asked,
    /// Killed if it does not end by itself, with so much time after that.
    Forced(Duration),
    /// Its terminals go on without it.
    WithoutTerminals,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Order {
    Start {
        limit: Duration,
    },
    Stop {
        limit: Duration,
        how: How,
    },
    Restart {
        limit: Duration,
        terminals: TerminalFate,
    },
    Status,
}

#[derive(Debug)]
pub enum Asked {
    Help,
    Do {
        home: PathBuf,
        order: Order,
        output: Output,
    },
}

#[derive(Debug)]
pub enum Wrong {
    /// It is no such command.
    Usage(String),
    /// The options do not go together.
    Use(Failure, Output),
}

/// The options as they were typed, with their values.
struct Given(Vec<(&'static str, Option<String>)>);

impl Given {
    fn read(name: Name, arguments: impl Iterator<Item = OsString>) -> Result<Self, Wrong> {
        let removed: &[_] = match name {
            Name::Start | Name::Restart => &REMOVED,
            Name::Stop | Name::Status => &[],
        };
        let known = |text: &str| {
            let mut all = FOR_ALL.iter().chain(&SILENT).chain(name.own_options());
            if let Some(one) = all.find(|one| one.name == text || one.short == Some(text)) {
                return Some((one.name, one.value));
            }
            let one = removed.iter().find(|(name, ..)| *name == text)?;
            Some((one.0, one.1.then_some("<value>")))
        };
        let mut given = vec![];
        let mut others = 0;
        let mut arguments = arguments.map(|text| text.to_string_lossy().into_owned());
        while let Some(text) = arguments.next() {
            if !text.starts_with('-') || text == "-" {
                others += 1;
                continue;
            }
            let (option, joined) = match text.split_once('=') {
                Some((option, value)) => (option, Some(value.to_owned())),
                None => (&*text, None),
            };
            match (known(option), joined) {
                (Some((name, Some(_))), Some(value)) => given.push((name, Some(value))),
                (Some((name, Some(what))), None) => {
                    let missing =
                        || Wrong::Usage(format!("option '{name} {what}' argument missing"));
                    given.push((name, Some(arguments.next().ok_or_else(missing)?)));
                }
                (Some((name, None)), None) => given.push((name, None)),
                _ => return Err(Wrong::Usage(format!("unknown option '{text}'"))),
            }
        }
        if others > 0 && !given.iter().any(|(name, _)| *name == "--help") {
            return Err(Wrong::Usage(format!(
                "too many arguments for '{}'. Expected 0 arguments but got {others}.",
                name.as_str()
            )));
        }
        Ok(Self(given))
    }

    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|(given, _)| *given == name)
    }

    /// The last one counts.
    fn value(&self, name: &str) -> Option<&str> {
        let mut same = self.0.iter().rev().filter(|(given, _)| *given == name);
        same.next()?.1.as_deref()
    }

    fn seconds(&self, name: &str, usual: Duration) -> Result<Duration, Failure> {
        let Some(text) = self.value(name) else {
            return Ok(usual);
        };
        let seconds = text.trim().parse::<f64>().ok();
        let seconds = seconds.filter(|seconds| *seconds > 0.0);
        let limit = seconds.and_then(|seconds| Duration::try_from_secs_f64(seconds).ok());
        limit.ok_or_else(|| {
            let message = "Timeout must be a positive number of seconds.";
            Failure::new("INVALID_TIMEOUT", message)
        })
    }

    fn output(&self) -> Result<Output, Failure> {
        let format = self.value("--format").unwrap_or("table");
        let format = match format.trim().to_lowercase().as_str() {
            _ if self.has("--json") => Format::Json,
            "table" | "cli" => Format::Text,
            "json" => Format::Json,
            _ => {
                let message = format!("Unsupported output format: {format}");
                let failure = Failure::new("INVALID_FORMAT", message);
                return Err(failure.with_details("Supported formats: table, json"));
            }
        };
        Ok(Output {
            format,
            quiet: self.has("--quiet"),
            color: !self.has("--no-color"),
        })
    }

    fn home(
        &self,
        name: Name,
        variable: impl Fn(&str) -> Option<String>,
    ) -> Result<PathBuf, Failure> {
        for option in ["--home", HOST] {
            if self
                .value(option)
                .is_some_and(|text| text.trim().is_empty())
            {
                let message = format!("{option} requires a non-empty value.");
                return Err(Failure::new("TARGET_INVALID", message));
            }
            let mut all = self.0.iter().filter(|(given, _)| *given == option);
            let first = all.next();
            if all.any(|other| Some(other) != first) {
                let message = format!("Conflicting duplicate {option} selectors.");
                return Err(Failure::new("TARGET_AMBIGUOUS", message));
            }
        }
        let local = |what: &str| {
            let message =
                format!("This is a local operation; use --home. {what} is not supported.");
            Err(Failure::new("LOCAL_OPERATION", message))
        };
        if self.has(HOST) {
            return local(HOST);
        }
        // Paseo would go to that daemon. A start never does.
        let elsewhere = variable("PASEO_HOST").is_some_and(|host| !host.is_empty());
        if elsewhere && !self.has("--home") && name != Name::Start {
            return local("PASEO_HOST");
        }
        let given = self.value("--home");
        let places = Places::find(|name| match (name, given) {
            ("PASEO_HOME", Some(home)) => Some(home.to_owned()),
            _ => variable(name),
        })?;
        // Without a slash at the end.
        Ok(places.home.components().collect())
    }

    fn order(&self, name: Name) -> Result<Order, Failure> {
        Ok(match name {
            Name::Start => Order::Start {
                limit: self.seconds("--timeout", START_LIMIT)?,
            },
            Name::Stop => {
                let limit = self.seconds("--timeout", STOP_LIMIT)?;
                let how = match (self.has("--force"), self.has("--keep-terminals")) {
                    (true, true) => {
                        let message =
                            "--force kills terminals; it cannot be combined with --keep-terminals.";
                        return Err(Failure::new("INVALID_OPTIONS", message));
                    }
                    (true, false) => How::Forced(self.seconds("--kill-timeout", KILL_LIMIT)?),
                    (false, true) => How::WithoutTerminals,
                    (false, false) => How::Asked,
                };
                self.seconds("--kill-timeout", KILL_LIMIT)?;
                Order::Stop { limit, how }
            }
            Name::Restart => Order::Restart {
                limit: self.seconds("--timeout", START_LIMIT)?,
                terminals: match self.has("--kill-terminals") {
                    true => TerminalFate::End,
                    false => TerminalFate::Stay,
                },
            },
            Name::Status => Order::Status,
        })
    }

    fn check_removed(&self) -> Result<(), Failure> {
        let Some((name, _, setting)) = REMOVED.iter().find(|(name, ..)| self.has(name)) else {
            return Ok(());
        };
        let instead = match setting {
            Some(setting) => {
                format!("Set {setting} in config.json of the data folder, then start or restart.")
            }
            None => "Use paseo-daemon without a command for a daemon in the foreground.".into(),
        };
        Err(Failure::new(
            "REMOVED_LAUNCH_OPTION",
            format!(
                "{name} was removed. {instead} Settings in the environment belong to paseo-daemon without a command."
            ),
        ))
    }
}

pub fn read(
    name: Name,
    arguments: impl Iterator<Item = OsString>,
    variable: impl Fn(&str) -> Option<String>,
) -> Result<Asked, Wrong> {
    let given = Given::read(name, arguments)?;
    if given.has("--help") {
        return Ok(Asked::Help);
    }
    let usual = Output {
        format: Format::Text,
        quiet: false,
        color: !given.has("--no-color"),
    };
    let output = given
        .output()
        .map_err(|failure| Wrong::Use(failure, usual))?;
    let whole = || {
        given.check_removed()?;
        let home = given.home(name, variable)?;
        Ok((home, given.order(name)?))
    };
    let (home, order) = whole().map_err(|failure| Wrong::Use(failure, output))?;
    Ok(Asked::Do {
        home,
        order,
        output,
    })
}

pub fn help(name: Name) -> String {
    let options = FOR_ALL.iter().chain(name.own_options());
    let options = options.map(|one| (one.term(), one.about));
    format!(
        "Usage: paseo-daemon {} [options]\n\n{}\n\nOptions:\n{}",
        name.as_str(),
        name.about(),
        columns(options)
    )
}

pub fn overview() -> String {
    let commands = Name::ALL.map(|name| (format!("{} [options]", name.as_str()), name.about()));
    let import = (
        "import [options]".to_owned(),
        "Copy projects and chats from Paseo",
    );
    format!(
        "Usage: paseo-daemon [options] [command]\n\nWithout a command, the daemon runs in the foreground.\n\nCommands:\n{}",
        columns(commands.into_iter().chain([import]))
    )
}

fn columns(lines: impl Iterator<Item = (String, &'static str)>) -> String {
    let lines: Vec<_> = lines.collect();
    let width = lines.iter().map(|(term, _)| term.len()).max().unwrap_or(0);
    let lines = lines.iter();
    let lines = lines.map(|(term, about)| format!("  {term:width$}  {about}"));
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(name: Name, typed: &str, set: &[(&str, &str)]) -> Result<Asked, Wrong> {
        let arguments = typed.split(' ').filter(|text| !text.is_empty());
        read(name, arguments.map(OsString::from), |name| match name {
            "HOME" => Some("/home/user".into()),
            name => {
                let set = set.iter().find(|(one, _)| *one == name);
                set.map(|(_, value)| (*value).to_owned())
            }
        })
    }

    fn order(name: Name, typed: &str) -> Order {
        match asked(name, typed, &[]).unwrap() {
            Asked::Do { order, .. } => order,
            Asked::Help => panic!("it is only help"),
        }
    }

    fn code(name: Name, typed: &str, set: &[(&str, &str)]) -> String {
        match asked(name, typed, set).unwrap_err() {
            Wrong::Use(failure, _) => failure.code,
            Wrong::Usage(text) => text,
        }
    }

    #[test]
    fn options_choose_how_a_daemon_ends() {
        let limit = STOP_LIMIT;
        let how = How::Asked;
        assert_eq!(order(Name::Stop, ""), Order::Stop { limit, how });
        let how = How::Forced(Duration::from_millis(1500));
        let limit = Duration::from_secs(2);
        let typed = "--timeout=2 --kill-timeout 1.5 --force";
        assert_eq!(order(Name::Stop, typed), Order::Stop { limit, how });
        let both = "--force --keep-terminals";
        assert_eq!(code(Name::Stop, both, &[]), "INVALID_OPTIONS");
        for wrong in ["0", "-1", "soon", "NaN", "inf"] {
            let typed = format!("--timeout {wrong}");
            assert_eq!(code(Name::Stop, &typed, &[]), "INVALID_TIMEOUT");
        }
    }

    #[test]
    fn a_command_finds_one_folder_or_refuses() {
        let home = |typed: &str, set: &[(&str, &str)]| match asked(Name::Status, typed, set) {
            Ok(Asked::Do { home, .. }) => home.to_string_lossy().into_owned(),
            other => panic!("{other:?}"),
        };
        assert_eq!(home("", &[]), "/home/user/.paseo-rs");
        let set = [("PASEO_HOME", "/a"), ("PASEO_HOST", "x:1")];
        assert_eq!(home("--home /b/", &set), "/b");
        assert_eq!(home("", &set[..1]), "/a");
        assert_eq!(code(Name::Stop, "", &set), "LOCAL_OPERATION");
        assert!(asked(Name::Start, "", &set).is_ok());
        assert_eq!(code(Name::Stop, "--host x:1", &[]), "LOCAL_OPERATION");
        assert_eq!(code(Name::Stop, "--home=", &set), "TARGET_INVALID");
        let two = "--home /a --home /b";
        assert_eq!(code(Name::Stop, two, &[]), "TARGET_AMBIGUOUS");
    }

    #[test]
    fn mistakes_are_told_in_words_of_paseo() {
        let told = |name, typed| code(name, typed, &[]);
        assert_eq!(told(Name::Stop, "--nope"), "unknown option '--nope'");
        assert_eq!(told(Name::Stop, "--force=1"), "unknown option '--force=1'");
        assert_eq!(told(Name::Stop, "--port 1"), "unknown option '--port'");
        assert_eq!(told(Name::Start, "--port 1"), "REMOVED_LAUNCH_OPTION");
        assert_eq!(told(Name::Restart, "--no-relay"), "REMOVED_LAUNCH_OPTION");
        assert_eq!(told(Name::Start, "-o yaml"), "INVALID_FORMAT");
        let missing = "option '--timeout <seconds>' argument missing";
        assert_eq!(told(Name::Stop, "--timeout"), missing);
        let many = "too many arguments for 'stop'. Expected 0 arguments but got 2.";
        assert_eq!(told(Name::Stop, "a b"), many);
    }
}
