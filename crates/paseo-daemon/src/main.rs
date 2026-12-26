//! A Paseo daemon in Rust. It speaks the protocol of Paseo 0.22.4.
//!
//! The program runs as three processes: a supervisor, a worker that the supervisor starts, and one
//! that has the programs of all terminals and outlives both.

mod adapters;
mod agent_keys;
mod agent_tools;
mod agents;
mod catalogs;
mod code_hosts;
mod commands;
mod config;
mod connections;
mod followers;
mod icons;
mod import;
mod installations;
mod lifecycle;
mod live_diffs;
mod older_agents;
mod open_files;
mod passwords;
mod program_updates;
mod project_configs;
mod providers;
mod pushes;
mod schedules;
mod scripts;
mod setups;
mod skills;
mod supervisor;
mod terminal_worker;
mod terminals;
mod updates;
mod watches;
mod worker;
mod workspaces;

use std::ffi::OsStr;
use std::process::ExitCode;

use anyhow::bail;

use tracing::level_filters::LevelFilter;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::adapters::log_lines::{FATAL, LogLines};
use crate::config::{Config, LogLevel, LogPlace, LogStyle, Places, Variables};

/// Options that count before what the environment says, with the variable and the value that they
/// stand for. Where two name the same variable, the later one here wins.
const OPTIONS: [(&str, &str, &str); 7] = [
    ("--relay", "PASEO_RELAY_ENABLED", "1"),
    ("--no-relay", "PASEO_RELAY_ENABLED", "0"),
    ("--relay-use-tls", "PASEO_RELAY_USE_TLS", "1"),
    // Paseo has no variables for these two.
    (config::NO_TOOLS, config::NO_TOOLS, "1"),
    (
        config::NO_TOOLS_FOR_AGENTS,
        config::NO_TOOLS_FOR_AGENTS,
        "1",
    ),
    ("--web-ui", "PASEO_WEB_UI_ENABLED", "1"),
    ("--no-web-ui", "PASEO_WEB_UI_ENABLED", "0"),
];

/// The first option when this program becomes the one that runs in a terminal.
const STARTER: &str = "terminal-starter";

/// Sends what happens to the supervisor, which has the log.
fn write_log(style: LogStyle) {
    let level = match style.level {
        LogLevel::Trace => LevelFilter::TRACE,
        LogLevel::Debug => LevelFilter::DEBUG,
        LogLevel::Info => LevelFilter::INFO,
        LogLevel::Warn => LevelFilter::WARN,
        LogLevel::Error => LevelFilter::ERROR,
        LogLevel::Fatal => LevelFilter::OFF,
    };
    // Libraries say everything that goes over a connection at the lowest levels, with passwords and keys.
    let shown = Targets::new()
        .with_default(level.min(LevelFilter::INFO))
        .with_target("paseo", level)
        .with_target(FATAL, LevelFilter::ERROR);
    tracing_subscriber::registry()
        .with(shown)
        .with(LogLines::new(style.format))
        .init();
}

fn main() -> ExitCode {
    open_files::allow_many();
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next();
    let first = first.as_deref().and_then(OsStr::to_str);
    if let Some(name) = first.and_then(commands::Name::find) {
        return commands::run(name, arguments);
    }
    match first {
        Some("help" | "-h" | "--help") => {
            commands::overview();
            return ExitCode::SUCCESS;
        }
        Some(STARTER) => return paseo_terminals::become_program(arguments),
        Some(terminal_worker::LAUNCHER) => return terminal_worker::run_launcher(arguments),
        Some(terminal_worker::MARKER) => return terminal_worker::run_worker(arguments),
        Some(import::COMMAND) => return import::run(arguments),
        _ => {}
    }
    let mut options: Vec<String> = std::env::args().skip(1).collect();
    if first == Some(commands::BACKGROUND) {
        // Whoever ends the terminal or the group of the command must not end the daemon. It can only fail if nobody
        // else is in the group.
        let _ = rustix::process::setsid();
        options.remove(0);
    }
    let is_worker = options
        .first()
        .is_some_and(|first| first == supervisor::WORKER);
    if is_worker {
        options.remove(0);
    }
    let unknown = options
        .iter()
        .find(|option| OPTIONS.iter().all(|(known, ..)| known != option));
    let unknown = unknown.cloned();
    let given = options.clone();
    let variable = move |name: &str| {
        let mut chosen = OPTIONS.iter().rev().filter(|(_, set, _)| *set == name);
        match chosen.find(|(option, ..)| given.iter().any(|given| given == option)) {
            Some((.., value)) => Some((*value).to_owned()),
            None => std::env::var(name).ok(),
        }
    };
    if is_worker {
        let places = Places::find(&variable);
        let style = places.map(|places| LogStyle::find(&places.home, &variable));
        write_log(style.unwrap_or_default());
        let config = Config::load(&variable).map(|mut config| {
            config.settings = config.settings.with_variables(Variables::new(variable));
            config
        });
        let ended = config.and_then(work);
        // Threads that wait for the disk or for input must not hold up the end.
        std::process::exit(match ended {
            Ok(()) => 0,
            Err(error) => {
                tracing::error!(target: FATAL, "{error:#}");
                1
            }
        });
    }
    let places = Places::find(&variable);
    let mut log = None;
    let ended = places.and_then(|places| {
        // A failure is written there until the user's own place is known.
        let usual = log.insert(LogPlace::usual(&places.home));
        *usual = LogPlace::find(&places.home, &variable)?;
        if let Some(argument) = unknown {
            bail!("unknown option: {argument}");
        }
        supervise(
            &places,
            usual.clone(),
            variable("PASEO_DESKTOP_MANAGED").as_deref() == Some("1"),
            &options,
        )
    });
    match ended {
        Ok(code) => code.into(),
        Err(error) => {
            supervisor::report_failure(log, &error);
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn supervise(
    places: &Places,
    log: LogPlace,
    desktop: bool,
    options: &[String],
) -> anyhow::Result<u8> {
    supervisor::run(&places.home, log, desktop, options).await
}

/// The stack of each thread. The usual 2 MiB are not enough for a build without optimization, which keeps far more there:
/// a turn of an agent could end the whole daemon. Only what a thread uses takes up memory.
const STACK: usize = 8 * 1024 * 1024;

fn work(config: Config) -> anyhow::Result<()> {
    let mut threads = tokio::runtime::Builder::new_multi_thread();
    let threads = threads.enable_all().thread_stack_size(STACK).build()?;
    threads.block_on(worker::run(config))
}
