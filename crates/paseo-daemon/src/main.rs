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

use crate::adapters::storage::Storage;
use crate::adapters::{identity, machine, mock};
use crate::agents::Agents;
use crate::config::Config;
use crate::connections::{Creations, Daemon, ServerIdentity};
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
    let updates = Arc::new(Updates::default());
    let workspaces = Directory::load(
        &config.home,
        identity.server_id.clone(),
        config.user_home,
        Arc::clone(&updates),
    )?;
    let mut providers: Vec<(&'static str, Arc<dyn Provider>)> = vec![];
    if config.development {
        providers.push((mock::ID, Arc::new(mock::Mock)));
    }
    identity::key_pair(&config.home)?;
    let storage = Storage::open(&config.home)?;
    let daemon = Arc::new(Daemon {
        agents: Agents::load(providers, storage, Arc::clone(&updates)).await?,
        creations: Creations::new(config.home.join("creations")),
        updates,
        identity,
        passwords,
        workspaces,
    });

    let listener = TcpListener::bind(&config.listen)
        .await
        .with_context(|| format!("cannot listen on {}", config.listen))?;
    tracing::info!(listen = %listener.local_addr()?, home = %config.home.display(), "ready");
    axum::serve(listener, connections::routes(Arc::clone(&daemon)))
        .with_graceful_shutdown(asked_to_stop()?)
        .await?;
    daemon.agents.close().await;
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
