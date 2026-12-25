//! A report about the daemon and its machine that a user can send along with a question.
//!
//! Secrets are taken out of the whole text at the end, whichever part they came from.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use jiff::{SignedDuration, Timestamp};
use paseo_protocol::{
    DiagnosticsRequest, DiagnosticsResponse, DiagnosticsResponsePayload,
    SessionOutboundMessage as Answer,
};

use super::Daemon;
use super::outbox::Outbox;
use super::server_info::PASEO_VERSION;
use super::watching;
use crate::adapters::machine;

const LOG_LINES: usize = 80;
const LOG_BYTES: u64 = 64 * 1024;
const HIDDEN: &str = "[redacted]";

type Entries = Vec<(&'static str, String)>;

pub async fn answer(daemon: &Daemon, request: DiagnosticsRequest, outbox: &Outbox) -> Answer {
    let home = daemon.workspaces.home();
    let (process, system, disk, tools) = tokio::join!(
        process(daemon, home),
        system(),
        disk(home),
        machine::tools(["git", "gh"]),
    );
    let mut parts = vec![
        section(
            "Paseo diagnostics",
            vec![
                ("Collected at", format!("{:.3}", Timestamp::now())),
                ("Server ID", daemon.identity.server_id.clone()),
                ("Daemon version", PASEO_VERSION.into()),
            ],
        ),
        section("Session observations", observations(daemon, outbox).await),
        section("Daemon process", process),
        section("Runtime config", runtime(daemon)),
        section("System", system),
        section("Disk", disk),
        section("Agents", agents(daemon).await),
        section("Workspaces", workspaces(daemon).await),
        section("Providers", providers(daemon).await),
        section("Connections", connections(daemon)),
        section("Tools", tools.into()),
    ];
    let log = home.join("daemon.log");
    let shown = log.display().to_string();
    let tail = tokio::task::spawn_blocking(move || tail(&log)).await;
    let tail = match tail.map_err(std::io::Error::other).flatten() {
        Ok(lines) if lines.is_empty() => "  No log lines found".into(),
        Ok(lines) => lines,
        Err(error) => format!("  Error: {error}"),
    };
    parts.push(format!("Daemon log tail\n  Path: {shown}\n{tail}"));
    let mut text = parts.join("\n\n").replace(&daemon.listen, HIDDEN);
    let relay = daemon.relay.status();
    for place in [relay.endpoint, relay.public_endpoint] {
        if !place.is_empty() {
            text = text.replace(&place, HIDDEN);
        }
    }
    let payload = DiagnosticsResponsePayload {
        request_id: request.request_id,
        diagnostic: without_secrets(&text),
        extra: Default::default(),
    };
    Answer::DiagnosticsResponse(Box::new(DiagnosticsResponse {
        r#type: Default::default(),
        payload,
    }))
}

fn runtime(daemon: &Daemon) -> Entries {
    let relay = daemon.relay.status();
    let is_set = |place: &str| (!place.is_empty()).to_string();
    vec![
        ("Listen", "direct TCP".into()),
        ("Relay enabled", relay.enabled.to_string()),
        ("Relay endpoint configured", is_set(&relay.endpoint)),
        (
            "Relay public endpoint configured",
            is_set(&relay.public_endpoint),
        ),
        ("Relay TLS", relay.use_tls.to_string()),
        ("Relay public TLS", relay.public_use_tls.to_string()),
    ]
}

fn section(title: &str, entries: Entries) -> String {
    let entries = entries.into_iter();
    let lines = entries.map(|(label, value)| format!("\n  {label}: {value}"));
    title.to_owned() + &lines.collect::<String>()
}

/// Of the connection that asks.
async fn observations(daemon: &Daemon, outbox: &Outbox) -> Entries {
    let (subscriptions, kinds) = outbox.followed();
    let (lists, shown) = outbox.followed_terminals();
    let (folders, forges) = watching::observed(daemon, outbox).await;
    vec![
        ("Registrations", subscriptions.to_string()),
        ("Source registrations", subscriptions.to_string()),
        ("Producer listeners", kinds.to_string()),
        ("Git observations", folders.to_string()),
        ("Forge observations", forges.to_string()),
        ("Terminal directories", lists.to_string()),
        ("Terminal output", shown.to_string()),
    ]
}

async fn process(daemon: &Daemon, home: &Path) -> Entries {
    let program = std::env::current_exe();
    let variable = |name| std::env::var(name).unwrap_or_else(|_| "unset".into());
    let started: Option<Timestamp> = daemon.identity.started_at.parse().ok();
    vec![
        ("PID", std::process::id().to_string()),
        (
            "Program",
            program.map_or_else(|error| error.to_string(), |path| path.display().to_string()),
        ),
        ("PATH", variable("PATH")),
        ("Shell", variable("SHELL")),
        (
            "Uptime",
            or_unknown(started.map(|at| lasted(Timestamp::now().duration_since(at)))),
        ),
        ("Paseo home", home.display().to_string()),
        ("RSS", or_unknown(machine::memory_used().await.map(size))),
    ]
}

async fn system() -> Entries {
    let (name, load, memory) = tokio::join!(machine::system(), machine::load(), machine::memory());
    let cores = std::thread::available_parallelism().ok();
    vec![
        ("OS", or_unknown(name)),
        (
            "Platform",
            format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        ),
        (
            "CPU cores",
            or_unknown(cores.map(|cores| cores.to_string())),
        ),
        ("Load avg", or_unknown(load)),
        ("Memory", or_unknown(memory.map(size))),
    ]
}

async fn disk(home: &Path) -> Entries {
    let room = machine::disk(home).await;
    let room = room.map(|(free, all)| format!("{} / {}", size(free), size(all)));
    vec![
        ("Path", home.display().to_string()),
        ("Free", or_unknown(room)),
    ]
}

async fn agents(daemon: &Daemon) -> Entries {
    let agents = daemon.agents.also_internal().await;
    let questions: usize = agents.iter().map(|agent| agent.requests().len()).sum();
    let statuses = agents
        .iter()
        .map(|agent| format!("{:?}", agent.status()).to_lowercase());
    vec![
        ("Total", agents.len().to_string()),
        (
            "By provider",
            counted(agents.iter().map(|agent| agent.provider.clone())),
        ),
        ("By lifecycle", counted(statuses)),
        ("Pending permissions", questions.to_string()),
    ]
}

async fn workspaces(daemon: &Daemon) -> Entries {
    let ((projects, all_projects), (workspaces, all_workspaces)) = daemon.workspaces.counts().await;
    let of = |active, all| format!("{active} active / {all} total");
    vec![
        ("Projects", of(projects, all_projects)),
        ("Workspaces", of(workspaces, all_workspaces)),
    ]
}

async fn providers(daemon: &Daemon) -> Entries {
    let catalogs = daemon.agents.catalogs();
    let all = daemon.installations.present(catalogs, false).await;
    let missing = all.iter().filter_map(|found| match &found.is_there {
        Ok(true) => None,
        Ok(false) => Some(found.provider.clone()),
        Err(error) => Some(format!("{} ({error})", found.provider)),
    });
    let missing: Vec<_> = missing.collect();
    vec![
        ("Total", all.len().to_string()),
        ("Available", (all.len() - missing.len()).to_string()),
        ("Unavailable", listed(&missing)),
    ]
}

fn connections(daemon: &Daemon) -> Entries {
    let sessions = daemon.sessions.all();
    let connections: Vec<_> = sessions.iter().map(|session| session.seen().1).collect();
    let gone = connections.iter().filter(|count| **count == 0).count();
    let open: usize = connections.iter().sum();
    vec![
        ("Clients", (sessions.len() - gone).to_string()),
        ("Lost clients that may come back", gone.to_string()),
        ("Open connections", open.to_string()),
    ]
}

fn counted(names: impl Iterator<Item = String>) -> String {
    let mut counts = BTreeMap::<_, usize>::new();
    for name in names {
        *counts.entry(name).or_default() += 1;
    }
    let counts = counts.iter().map(|(name, count)| format!("{name}={count}"));
    listed(&counts.collect::<Vec<_>>())
}

fn listed<T: std::borrow::Borrow<str>>(names: &[T]) -> String {
    match names {
        [] => "none".into(),
        names => names.join(", "),
    }
}

fn or_unknown(value: Option<String>) -> String {
    value.unwrap_or_else(|| "unknown".into())
}

fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    // A size only loses digits here that nobody sees.
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

fn lasted(time: SignedDuration) -> String {
    let seconds = time.as_secs().max(0);
    let (hours, minutes, rest) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    match (hours, minutes) {
        (0, 0) => format!("{rest}s"),
        (0, _) => format!("{minutes}m {rest}s"),
        _ => format!("{hours}h {minutes}m {rest}s"),
    }
}

/// The last lines of a log.
fn tail(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(LOG_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![];
    file.take(LOG_BYTES).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<_> = text.lines().filter(|line| !line.is_empty()).collect();
    let last = lines.iter().skip(lines.len().saturating_sub(LOG_LINES));
    Ok(last
        .map(|line| format!("  {line}"))
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Takes out what follows a word such as `token=`, and links that let somebody in.
fn without_secrets(text: &str) -> String {
    const LINK: &str = "paseo://";
    const WORDS: [&str; 10] = [
        "password",
        "token",
        "secret",
        "authorization",
        "apikey",
        "api_key",
        "api-key",
        "publickey",
        "publickeyb64",
        "relaykey",
    ];
    // Keeps the length of the text, so that places in one are places in the other.
    let lower = text.to_ascii_lowercase();
    let mut safe = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(next) = text[at..].chars().next() {
        let secret = if lower[at..].starts_with(LINK) {
            let start = at + LINK.len();
            Some((start, end(text, start, char::is_whitespace)))
        } else {
            // In an address, `key=` alone is one too.
            let key = ["?key", "&key"].iter();
            let mut words = WORDS.iter().chain(key);
            words.find_map(|word| {
                lower[at..]
                    .starts_with(word)
                    .then(|| value(text, at + word.len()))?
            })
        };
        match secret {
            Some((start, end)) if start < end => {
                safe += &text[at..start];
                safe += HIDDEN;
                at = end;
            }
            _ => {
                safe.push(next);
                at += next.len_utf8();
            }
        }
    }
    safe
}

/// Where the value is that belongs to a name which ends at `at`.
fn value(text: &str, at: usize) -> Option<(usize, usize)> {
    let blank = |from: usize| from + text[from..].len() - text[from..].trim_start().len();
    // JSON has the name in quotes, and JSON inside a text has them with a backslash.
    let rest = text[at..].trim_start_matches(['\\', '"', '\'']);
    let sign = blank(text.len() - rest.len());
    if !text[sign..].starts_with([':', '=']) {
        return None;
    }
    let mut start = blank(sign + 1);
    let rest = text[start..].trim_start_matches('\\');
    let quoted = rest.chars().next().filter(|c| matches!(c, '"' | '\''));
    if let Some(quote) = quoted {
        start = text.len() - rest.len() + 1;
        return Some((start, end(text, start, |c| c == quote || c == '\n')));
    }
    let stop = |c: char| c.is_whitespace() || matches!(c, ',' | '}' | '&' | '"' | '\'');
    let mut stopped = end(text, start, stop);
    let kind = &text[start..stopped];
    if ["bearer", "basic"]
        .iter()
        .any(|one| kind.eq_ignore_ascii_case(one))
    {
        // The secret is the next word.
        stopped = end(text, blank(stopped), stop);
    }
    Some((start, stopped))
}

fn end(text: &str, start: usize, stop: impl Fn(char) -> bool) -> usize {
    text[start..]
        .find(stop)
        .map_or(text.len(), |length| start + length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn secrets_are_taken_out() {
        for (text, expected) in [
            ("open paseo://pair?x=1 now", "open paseo://[redacted] now"),
            ("/ws?key=abc&x=1", "/ws?key=[redacted]&x=1"),
            ("Token: abc, next", "Token: [redacted], next"),
            ("password = \"a b\" c", "password = \"[redacted]\" c"),
            (
                r#"{"apiKey":"s","x":1}"#,
                r#"{"apiKey":"[redacted]","x":1}"#,
            ),
            (r#"{\"token\":\"s\"}"#, r#"{\"token\":\"[redacted]"}"#),
            ("Authorization: Bearer abc é", "Authorization: [redacted] é"),
            ("GITHUB_TOKEN=abc", "GITHUB_TOKEN=[redacted]"),
            ("password", "password"),
            ("the token é is gone", "the token é is gone"),
            ("monkey=1 secret=", "monkey=1 secret="),
        ] {
            assert_eq!(without_secrets(text), expected);
        }
    }

    #[test]
    fn numbers_are_short() {
        let sizes = [0, 1023, 1536, 5 << 30, 3 << 50].map(size);
        let expected = ["0 B", "1023 B", "1.5 KiB", "5.0 GiB", "3072.0 TiB"];
        assert_eq!(sizes, expected);
        let times = [-1, 59, 61, 7325].map(|time| lasted(SignedDuration::from_secs(time)));
        assert_eq!(times, ["0s", "59s", "1m 1s", "2h 2m 5s"]);
    }

    #[test]
    fn only_the_last_lines_of_a_log_are_shown() {
        let folder = TestFolder::new();
        let path = folder.0.join("daemon.log");
        assert!(tail(&path).is_err());
        let lines: Vec<_> = (0..100).map(|line| format!("{line}\n\n")).collect();
        std::fs::write(&path, lines.concat()).unwrap();
        let shown = tail(&path).unwrap();
        assert_eq!(shown.lines().count(), LOG_LINES);
        assert!(shown.starts_with("  20\n") && shown.ends_with("  99"));
    }
}
