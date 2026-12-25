//! The report about the app and the hosts that it knows, in Paseo's words. A user reads it, and can
//! copy it for somebody who helps.
//!
//! A [`Report`] takes one part after the other. Only [`Report::finish`] gives its text away, because
//! that takes the secrets out of all parts, also out of what a daemon wrote.

mod secrets;

use std::fmt::{Display, Write};

pub use secrets::Secrets;

/// What is known of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App<'a> {
    /// When the report was made.
    pub time: &'a str,
    pub version: &'a str,
    pub platform: &'a str,
    pub is_desktop: bool,
    pub hosts: usize,
}

/// How far the app came with a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Connecting,
    Online,
    Offline,
    Error,
}

impl Reach {
    const fn text(self) -> &'static str {
        match self {
            Self::Connecting => "connecting",
            Self::Online => "online",
            Self::Offline => "offline",
            Self::Error => "error",
        }
    }
}

/// Whether the app has the list of a host's agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Directory {
    Idle,
    Loading,
    /// It had them before.
    LoadingAgain,
    Ready,
    Failed,
    FailedAgain,
}

impl Directory {
    const fn text(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Loading => "initial_loading",
            Self::LoadingAgain => "revalidating",
            Self::Ready => "ready",
            Self::Failed => "error_before_first_success",
            Self::FailedAgain => "error_after_ready",
        }
    }
}

/// A way to a host. The report never says where it leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Direct,
    Socket,
    Pipe,
    Relay,
    Routed,
    Unknown,
}

impl Way {
    /// What Paseo keeps in its list of hosts.
    pub fn read(kind: &str) -> Self {
        match kind {
            "directTcp" => Self::Direct,
            "directSocket" => Self::Socket,
            "directPipe" => Self::Pipe,
            "relay" => Self::Relay,
            "routed" => Self::Routed,
            _ => Self::Unknown,
        }
    }

    const fn text(self) -> &'static str {
        match self {
            Self::Direct => "direct TCP",
            Self::Socket => "local socket",
            Self::Pipe => "local pipe",
            Self::Relay => "relay",
            Self::Routed => "routed",
            Self::Unknown => "unknown",
        }
    }
}

/// Whether a host answers on a way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Probe {
    Unknown,
    Pending,
    /// After so many milliseconds.
    Available(f64),
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Connection {
    pub way: Way,
    pub is_active: bool,
    pub probe: Probe,
}

/// What the app knows of its connection to a host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link<'a> {
    pub reach: Reach,
    /// The way that is used, also while it fails.
    pub active: Option<Way>,
    /// Since when it is online.
    pub online: Option<&'a str>,
    pub error: Option<&'a str>,
    pub directory: Directory,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Host<'a> {
    pub id: &'a str,
    pub label: &'a str,
    /// `None` if the app did not try to reach it yet.
    pub link: Option<Link<'a>>,
    /// All ways that are kept.
    pub connections: Vec<Connection>,
}

/// What a daemon said about itself.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Server<'a> {
    pub id: &'a str,
    pub hostname: Option<&'a str>,
    pub version: Option<&'a str>,
    pub is_managed_by_desktop: Option<bool>,
    pub features: Vec<&'a str>,
}

/// What asking a host brought.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer<'a> {
    /// There was nobody to ask.
    NotConnected,
    /// So many milliseconds went by.
    Latency(f64),
    /// The daemon's own report.
    Daemon(&'a str),
    /// An older daemon has none.
    Unsupported,
    Failed(&'a str),
}

/// Its text can still hold secrets until it is finished.
#[derive(Default)]
pub struct Report(Vec<String>);

impl Report {
    #[must_use]
    pub fn new(app: &App) -> Self {
        let mut report = Self::default();
        report.part(
            "Paseo app diagnostics".into(),
            &[
                ("Collected at", &app.time),
                ("App version", &app.version),
                ("Platform", &app.platform),
                ("Desktop app", &app.is_desktop),
                ("Saved hosts", &app.hosts),
            ],
        );
        report
    }

    /// The last lines of the desktop app's own log, or why they can't be read.
    pub fn app_log(&mut self, lines: Result<&str, &str>) {
        let title = "Desktop app log tail";
        match lines {
            Ok("") => self.0.push(format!("{title}\n  No log lines found")),
            Ok(lines) => {
                let mut part = title.to_owned();
                for line in lines.lines() {
                    write!(part, "\n  {line}").expect("a text takes everything");
                }
                self.0.push(part);
            }
            Err(why) => self.part(title.into(), &[("Error", &why)]),
        }
    }

    pub fn host(&mut self, host: &Host) {
        let link = host.link.as_ref();
        let status = link.map_or("not started", |link| link.reach.text());
        let active = link.and_then(|link| link.active).map_or("none", Way::text);
        let online = link.and_then(|link| link.online).unwrap_or("unknown");
        let error = link.and_then(|link| link.error).unwrap_or("none");
        let directory = link.map_or("unknown", |link| link.directory.text());
        self.part(
            format!("Host: {}", host.label),
            &[
                ("Server ID", &host.id),
                ("Status", &status),
                ("Active connection", &active),
                ("Last online", &online),
                ("Last error", &error),
                ("Agent directory", &directory),
            ],
        );
        let part = self.0.last_mut().expect("it was just added");
        for (index, connection) in host.connections.iter().enumerate() {
            let way = connection.way.text();
            let active = if connection.is_active {
                "active"
            } else {
                "inactive"
            };
            let probe = match connection.probe {
                Probe::Unknown => "unknown".into(),
                Probe::Pending => "pending".into(),
                Probe::Available(time) => format!("available, latency={}", milliseconds(time)),
                Probe::Unavailable => "unavailable".into(),
            };
            let label = format!("Connection {}", index + 1);
            line(part, &label, &format!("{way}, {active}, probe={probe}"));
        }
    }

    /// `None` if the daemon said nothing.
    pub fn server(&mut self, server: Option<&Server>) {
        let Some(server) = server else {
            self.part("Server info".into(), &[("Status", &"not received")]);
            return;
        };
        let is_managed = match server.is_managed_by_desktop {
            None => "unknown",
            Some(true) => "yes",
            Some(false) => "no",
        };
        let mut features = server.features.clone();
        features.sort_unstable();
        let features = if features.is_empty() {
            "none".into()
        } else {
            features.join(", ")
        };
        self.part(
            "Server info".into(),
            &[
                ("Server ID", &server.id),
                ("Hostname", &server.hostname.unwrap_or("unknown")),
                ("Version", &server.version.unwrap_or("unknown")),
                ("Desktop managed", &is_managed),
                ("Features", &features),
            ],
        );
    }

    /// `label` is how the user calls the host.
    pub fn answer(&mut self, label: &str, answer: &Answer) {
        let (title, name, value) = match answer {
            Answer::Daemon(text) => {
                self.0.push((*text).to_owned());
                return;
            }
            Answer::NotConnected => ("Host diagnostics", "Status", "host is not connected".into()),
            Answer::Latency(time) => ("Host latency", "Active RTT", milliseconds(*time)),
            Answer::Unsupported => (
                "Daemon diagnostics",
                "Status",
                "unsupported by this daemon".into(),
            ),
            Answer::Failed(why) => ("Host diagnostics", "Error", (*why).to_owned()),
        };
        self.part(format!("{title}: {label}"), &[(name, &value)]);
    }

    /// The whole text, without `secrets` and without what looks like one.
    pub fn finish(self, secrets: &Secrets) -> String {
        secrets.remove_from(&self.0.join("\n\n"))
    }

    fn part(&mut self, title: String, lines: &[(&str, &dyn Display)]) {
        let mut part = title;
        for (label, value) in lines {
            line(&mut part, label, value);
        }
        self.0.push(part);
    }
}

fn line(part: &mut String, label: &str, value: &dyn Display) {
    write!(part, "\n  {label}: {value}").expect("a text takes everything");
}

/// In whole ones, as JavaScript rounds them.
fn milliseconds(time: f64) -> String {
    format!("{}ms", (time + 0.5).floor())
}
