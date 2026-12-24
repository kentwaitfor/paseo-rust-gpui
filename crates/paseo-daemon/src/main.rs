//! A Paseo daemon in Rust. It speaks the protocol of Paseo 0.22.4.
//!
//! The program runs as two processes: a supervisor, and a worker that the supervisor starts.

mod adapters;
mod agent_keys;
mod agent_tools;
mod agents;
mod catalogs;
mod config;
mod connections;
mod followers;
mod installations;
mod lifecycle;
mod older_agents;
mod passwords;
mod providers;
mod supervisor;
mod updates;
mod worker;
mod workspaces;

use std::process::ExitCode;

use anyhow::bail;

use crate::config::{Config, Places};

fn main() -> ExitCode {
    let variable = |name: &str| std::env::var(name).ok();
    let argument = std::env::args().nth(1);
    if argument.as_deref() == Some(supervisor::WORKER) {
        tracing_subscriber::fmt()
            .json()
            .with_writer(std::io::stderr)
            .init();
        let ended = Config::load(variable).and_then(work);
        // Threads that wait for the disk or for input must not hold up the end.
        std::process::exit(match ended {
            Ok(()) => 0,
            Err(error) => {
                tracing::error!("{error:#}");
                1
            }
        });
    }
    let places = Places::find(variable);
    let home = places.as_ref().ok().map(|places| places.home.clone());
    let ended = places.and_then(|places| match argument {
        Some(argument) => bail!("unknown option: {argument}"),
        None => supervise(
            &places,
            variable("PASEO_DESKTOP_MANAGED").as_deref() == Some("1"),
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
async fn supervise(places: &Places, desktop: bool) -> anyhow::Result<u8> {
    supervisor::run(&places.home, desktop).await
}

#[tokio::main]
async fn work(config: Config) -> anyhow::Result<()> {
    worker::run(config).await
}
