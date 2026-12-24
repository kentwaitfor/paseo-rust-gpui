//! A Paseo daemon in Rust. It speaks the protocol of Paseo 0.22.4.

mod adapters;
mod agents;
mod config;
mod connections;
mod passwords;
mod providers;
mod updates;
mod workspaces;

use std::sync::Arc;

use anyhow::Context;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

use crate::adapters::{identity, machine, mock};
use crate::agents::Agents;
use crate::config::Config;
use crate::connections::{Daemon, ServerIdentity};
use crate::passwords::Passwords;
use crate::providers::Provider;
use crate::updates::Updates;
use crate::workspaces::Directory;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .json()
        .with_writer(std::io::stderr)
        .init();
    let config = Config::load(|name| std::env::var(name).ok())?;
    let identity = ServerIdentity {
        server_id: identity::server_id(&config.home, config.server_id.as_deref())?,
        host_name: machine::host_name().await,
        machine_kind: machine::kind().await,
    };
    let passwords = Passwords::new(config.password)?;
    let workspaces = Directory::load(&config.home, identity.server_id.clone(), config.user_home)?;
    let mut providers: Vec<(&'static str, Box<dyn Provider>)> = vec![];
    if config.development {
        providers.push((mock::ID, Box::new(mock::Mock)));
    }
    let updates = Arc::new(Updates::default());
    let daemon = Arc::new(Daemon {
        agents: Agents::new(providers, Arc::clone(&updates)),
        updates,
        identity,
        passwords,
        workspaces,
    });

    let listener = TcpListener::bind(&config.listen)
        .await
        .with_context(|| format!("cannot listen on {}", config.listen))?;
    tracing::info!(listen = %listener.local_addr()?, home = %config.home.display(), "ready");
    axum::serve(listener, connections::routes(daemon))
        .with_graceful_shutdown(asked_to_stop()?)
        .await?;
    Ok(())
}

fn asked_to_stop() -> anyhow::Result<impl Future<Output = ()>> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    Ok(async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
        tracing::info!("stopping");
    })
}
