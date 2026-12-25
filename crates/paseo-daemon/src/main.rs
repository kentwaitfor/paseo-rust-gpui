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
mod config;
mod connections;
mod followers;
mod icons;
mod installations;
mod lifecycle;
mod live_diffs;
mod older_agents;
mod passwords;
mod project_configs;
mod providers;
mod scripts;
mod setups;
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

use crate::config::{Config, Places, Variables};

/// Options that count before what the environment says, with the variable and the value that they
/// stand for. Where two name the same variable, the later one here wins.
const OPTIONS: [(&str, &str, &str); 5] = [
    ("--relay", "PASEO_RELAY_ENABLED", "1"),
    ("--no-relay", "PASEO_RELAY_ENABLED", "0"),
    ("--relay-use-tls", "PASEO_RELAY_USE_TLS", "1"),
    ("--web-ui", "PASEO_WEB_UI_ENABLED", "1"),
    ("--no-web-ui", "PASEO_WEB_UI_ENABLED", "0"),
];

/// The first option when this program becomes the one that runs in a terminal.
const STARTER: &str = "terminal-starter";

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    match arguments.next().as_deref().and_then(OsStr::to_str) {
        Some(STARTER) => return paseo_terminals::become_program(arguments),
        Some(terminal_worker::LAUNCHER) => return terminal_worker::run_launcher(arguments),
        Some(terminal_worker::MARKER) => return terminal_worker::run_worker(arguments),
        _ => {}
    }
    let mut options: Vec<String> = std::env::args().skip(1).collect();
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
        tracing_subscriber::fmt()
            .json()
            .with_writer(std::io::stderr)
            .init();
        let config = Config::load(&variable).map(|mut config| {
            config.settings = config.settings.with_variables(Variables::new(variable));
            config
        });
        let ended = config.and_then(work);
        // Threads that wait for the disk or for input must not hold up the end.
        std::process::exit(match ended {
            Ok(()) => 0,
            Err(error) => {
                tracing::error!("{error:#}");
                1
            }
        });
    }
    let places = Places::find(&variable);
    let home = places.as_ref().ok().map(|places| places.home.clone());
    let ended = places.and_then(|places| match unknown {
        Some(argument) => bail!("unknown option: {argument}"),
        None => supervise(
            &places,
            variable("PASEO_DESKTOP_MANAGED").as_deref() == Some("1"),
            &options,
        ),
    });
    match ended {
        Ok(code) => code.into(),
        Err(error) => {
            supervisor::report_failure(home.as_deref(), &error);
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn supervise(places: &Places, desktop: bool, options: &[String]) -> anyhow::Result<u8> {
    supervisor::run(&places.home, desktop, options).await
}

/// The stack of each thread. The usual 2 MiB are not enough for a build without optimization, which keeps far more there:
/// a turn of an agent could end the whole daemon. Only what a thread uses takes up memory.
const STACK: usize = 8 * 1024 * 1024;

fn work(config: Config) -> anyhow::Result<()> {
    let mut threads = tokio::runtime::Builder::new_multi_thread();
    let threads = threads.enable_all().thread_stack_size(STACK).build()?;
    threads.block_on(worker::run(config))
}
