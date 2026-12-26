//! The process that does the work: it opens the data folder, listens, and ends in good order.

use std::net::SocketAddr;
use std::sync::{Arc, Weak};
use std::time::Duration;

use anyhow::{Context, bail};
use axum::serve::{ListenerExt, TapIo};
use axum::{Extension, Router};
use tokio::net::{TcpListener, TcpStream, UnixListener};
use tokio::signal::unix::{SignalKind, signal};

use crate::adapters::agent_hooks::AgentHooks;
use crate::adapters::catalog_file::CatalogFile;
use crate::adapters::equipped::{self, Door};
use crate::adapters::leftovers::Leftovers;
use crate::adapters::listening::{Address, Listener};
use crate::adapters::lock_file::Endpoints;
use crate::adapters::owner_socket::{self, OwnerSocket};
use crate::adapters::phones::PushService;
use crate::adapters::skills::SkillFolders;
use crate::adapters::storage::Storage;
use crate::adapters::{configured, git, identity, machine, opencode};
use crate::agents::Agents;
use crate::catalogs::{self, Catalogs, Known};
use crate::code_hosts::CodeHosts;
use crate::config::{Config, Settings, catalog_limit};
use crate::connections::{
    self, Creations, Daemon, Downloads, Lists, Pairing, Peer, Relay, Screens, ServerIdentity,
    Sessions, WebApp, agent_door, settings, terminal_reports,
};
use crate::icons::Icons;
use crate::installations::Installations;
use crate::lifecycle::{Notice, Stopping, TerminalFate, begun};
use crate::older_agents;
use crate::passwords::Passwords;
use crate::pushes::Pushes;
use crate::schedules::Schedules;
use crate::scripts::Scripts;
use crate::skills::Skills;
use crate::terminal_worker;
use crate::terminals::{self, Terminals};
use crate::updates::Updates;
use crate::watches::Watches;
use crate::workspaces::Directory;

/// How long the end may take. The supervisor is about to use force then.
const LIMIT: Duration = Duration::from_secs(10);
/// How long clients have to take their last messages. Longer than they wait for answers.
const GOODBYES: Duration = Duration::from_secs(4);

pub async fn run(config: Config) -> anyhow::Result<()> {
    let stopping = Stopping::new();
    stopping.obey_supervisor();
    let identity = ServerIdentity {
        server_id: identity::server_id(&config.home, config.server_id.as_deref())?,
        host_name: machine::host_name().await,
        machine_kind: machine::kind().await,
        desktop: config.desktop,
        started_at: format!("{:.3}", jiff::Timestamp::now()),
    };
    let server_id = identity.server_id.clone();
    let passwords = Passwords::new(config.password)?;
    let push_service = PushService::new(config.push_service.as_deref())
        .context("PASEO_PUSH_URL is not an address")?;
    git::limit(config.git);
    let updates = Arc::new(Updates::default());
    let workspaces = Directory::load(
        &config.home,
        identity.server_id.clone(),
        config.user_home.clone(),
        Arc::clone(&updates),
    )?;
    let workspaces = workspaces.with_worktrees(config.worktrees.clone());
    let development = config.development;
    let runtime = std::env::var("XDG_RUNTIME_DIR").ok();
    let own_place = OwnerSocket::place(&config.home, runtime.as_deref());
    // Then there is one socket for both, and everybody who can open it is the user.
    let is_own = matches!(&config.listen, Address::Socket(path) if *path == own_place);
    let network = match is_own {
        true => None,
        false => Some(config.listen.open().await?),
    };
    let bound = match &network {
        Some(Listener::Network(network)) => Some(network.local_addr()?),
        Some(Listener::Socket(..)) | None => None,
    };
    let (own_door, near) = agent_door::place(bound).await?;
    let door = Door {
        url: format!("{near}{}", agent_door::PATH),
        keys: Arc::default(),
    };
    let agent_keys = Arc::clone(&door.keys);
    let home = config.home.clone();
    let limit = std::env::var("PASEO_PROVIDER_REFRESH_TIMEOUT_MS").ok();
    let limit = limit.and_then(|limit| catalog_limit(limit.trim().parse().ok()?));
    let make = move |settings: &Settings| {
        let instructions = settings.instructions();
        let limit = settings.catalog_limit().or(limit);
        let tools = settings.chosen();
        let (settings, chosen) = settings.providers()?;
        let providers = configured::providers(settings, development, &instructions, &home);
        Ok(Known {
            settings: chosen,
            limit: limit.unwrap_or(catalogs::LIMIT),
            ..Known::new(equipped::providers(providers, &tools, &door))
        })
    };
    let known = make(&config.settings).context("config.json: agents.providers")?;
    let keys = identity::key_pair(&config.home)?;
    opencode::unpack_first(&config.home).context("cannot write the plugin for OpenCode")?;
    tokio::spawn(Leftovers::find(&config.home).end());
    let storage = Storage::open(&config.home)?;
    let user_home = config.user_home.to_string_lossy().into_owned();
    let catalogs = Catalogs::new(known, user_home, Arc::clone(&updates));
    let saved = config.home.join("cache/provider-catalogs.json");
    let catalogs = Arc::new(catalogs.keeping(CatalogFile::new(saved)));
    tokio::spawn(Arc::clone(&catalogs).keep_fresh());
    let agents = Arc::new(Agents::load(catalogs, storage, Arc::clone(&updates)).await?);
    older_agents::place(&agents, &workspaces).await?;

    let listen = match bound {
        Some(bound) => config.listen.with_port(bound),
        None => config.listen,
    };
    let listen = listen.to_string();
    settings::shown(&config.settings).context("config.json has a wrong setting")?;
    let prompt = config.settings.resume_prompt();
    let active = workspaces.active().await;
    let code_hosts = Arc::new(CodeHosts::default());
    let audience = Arc::new(Arc::downgrade(&agents));
    let schedules = Schedules::load(&config.home, Arc::<Weak<Agents>>::clone(&audience)).await?;
    agents.end_heartbeats(&schedules);
    // Before the followers, for whom an agent that watches something is not done.
    let sources = Arc::<CodeHosts>::clone(&code_hosts);
    let watches = Watches::start(&config.home, sources, audience).await;
    agents.forget_watches(&watches);
    // Before anything happens to the agents, so that their followers miss nothing.
    let followers = agents.tell_followers(server_id.clone()).await?;
    agents.go_on(prompt.as_deref(), &active).await;
    let own = tokio::task::block_in_place(|| OwnerSocket::bind(own_place));
    let own = match own {
        Err(error) if !is_own => {
            tracing::warn!(%error, "Failed to start local owner IPC listener; continuing without local owner IPC");
            None
        }
        own => Some(own.context("cannot open the owner socket")?),
    };
    let (socket, local) = own.unzip();
    let notice = socket.as_ref();
    let notice = notice.map(|socket| owner_socket::Notice::write(&config.home, socket, &server_id));
    let notice = notice.transpose()?;
    let cli = std::env::var("PASEO_CLI").ok();
    let start = terminals::start(cli.as_deref());
    let reports = Some(format!("{near}{}", terminal_reports::PATH));
    let launch = terminal_worker::launch(config.home.clone());
    let terminals = Terminals::load(
        config.home.clone(),
        launch,
        start,
        reports,
        Arc::clone(&updates),
    );
    let agent_hooks = AgentHooks::new(&config.user_home, |name| std::env::var(name).ok());
    agent_hooks
        .follow(|| config.settings.wants_agent_hooks())
        .await;
    let daemon = Arc::new(Daemon {
        terminals: terminals.await,
        agent_hooks,
        skills: Skills::new(SkillFolders::new(&config.user_home)),
        scripts: Scripts::new(Arc::clone(&updates)),
        agents,
        followers,
        icons: Icons::new(&config.home),
        installations: Arc::new(Installations::new(Arc::clone(&updates))),
        home: config.home.clone(),
        code_hosts,
        watches,
        schedules,
        creations: Creations::new(config.home.join("creations"), Arc::clone(&updates)),
        lists: Lists::default(),
        sessions: Sessions::new(Arc::clone(&updates)),
        updates,
        screens: Screens::default(),
        pushes: Pushes::load(&config.home, push_service),
        downloads: Downloads::default(),
        lanes: connections::Lanes::default(),
        diffs: Arc::default(),
        identity,
        passwords,
        agent_keys,
        settings: Arc::new(config.settings),
        providers: Box::new(make),
        origins: config.origins,
        host_names: config.host_names,
        workspaces,
        listen: listen.clone(),
        stopping: stopping.clone(),
        pairing: Pairing {
            public_key: keys.public,
            relay: config.relay.public.clone(),
        },
        relay: Relay::new(config.relay, keys.keys),
        web_app: WebApp {
            folder: config.web_app,
            proxies: config.proxies,
        },
    });
    connections::schedule_runs::begin(&daemon);
    tokio::spawn(connections::watching::keep(Arc::clone(&daemon)));
    let own = Arc::clone(&daemon);
    tokio::spawn(async move { own.scripts.look_after().await });
    let own = Arc::clone(&daemon);
    tokio::spawn(crate::agents::stop_idle(
        Arc::clone(&daemon.agents),
        move || own.settings.stops_idle_agents(),
    ));
    tokio::spawn(connections::host_looks::keep(Arc::clone(&daemon)));
    tokio::spawn(connections::merge_archives::keep(Arc::clone(&daemon)));
    tokio::spawn(connections::agent_commands::follow(Arc::clone(&daemon)));
    tokio::spawn(connections::follow_projects(Arc::clone(&daemon)));
    let followed = Arc::clone(&daemon);
    tokio::spawn(async move {
        let archived = |id: &str| followed.scripts.put_away(id);
        followed.workspaces.follow_repositories(archived).await;
    });
    connections::pushing::follow(Arc::clone(&daemon));
    let routes = connections::routes(Arc::clone(&daemon));
    let peer = match network {
        Some(Listener::Socket(..)) => Peer::Socket,
        _ => Peer::Network,
    };
    let strangers = routes.clone().layer(Extension(peer));
    let strangers = strangers_at(network, strangers, stopping.clone());
    let owner = owner_at(
        local,
        routes.layer(Extension(Peer::Owner)),
        stopping.clone(),
    );
    let servers = tokio::spawn(async { tokio::try_join!(strangers, owner) });
    if let Some(own_door) = own_door {
        let routes = agent_door::alone(Arc::clone(&daemon));
        let routes = routes.into_make_service_with_connect_info::<SocketAddr>();
        let door = axum::serve(without_delay(own_door), routes)
            .with_graceful_shutdown(begun(stopping.follow()));
        tokio::spawn(door.into_future());
    }
    Relay::follow(&daemon)?;
    stop_on_signals(stopping.clone())?;
    tracing::info!(listen, home = %config.home.display(), "ready");
    Notice::ready(Endpoints {
        listen,
        server_id,
        owner: socket
            .as_ref()
            .map(|socket| socket.path.to_string_lossy().into_owned()),
    })
    .send();

    begun(stopping.follow()).await;
    tracing::info!("stopping");
    daemon.schedules.stop();
    daemon.watches.close().await;
    daemon.followers.stop();
    daemon.agents.refuse_new();
    let end = async {
        // A client that does not listen must not keep the others' agents from being saved.
        if tokio::time::timeout(GOODBYES, stopping.all_done())
            .await
            .is_err()
        {
            tracing::warn!("some clients did not take their last messages");
            servers.abort();
        }
        if daemon.settings.resume_prompt().is_some() {
            daemon.agents.note_interrupted().await;
        }
        let terminals = async {
            match stopping.terminals() {
                TerminalFate::Stay => daemon.terminals.leave().await,
                // The supervisor tries again.
                TerminalFate::End => {
                    if let Err(error) = daemon.terminals.close().await {
                        tracing::error!("{error}");
                    }
                }
            }
        };
        let updates = daemon.installations.updates.stop();
        tokio::join!(daemon.agents.close(), terminals, updates);
    };
    let ended = tokio::time::timeout(LIMIT, end).await;
    drop((notice, socket));
    if ended.is_err() {
        bail!("the daemon did not end in time");
    }
    tracing::info!("Server closed");
    Ok(())
}

/// Serves whoever reaches the address of the daemon, until the daemon stops.
async fn strangers_at(
    at: Option<Listener>,
    routes: Router,
    stopping: Stopping,
) -> std::io::Result<()> {
    let end = begun(stopping.follow());
    match at {
        None => Ok(()),
        Some(Listener::Network(listener)) => {
            let routes = routes.into_make_service_with_connect_info::<SocketAddr>();
            axum::serve(without_delay(listener), routes)
                .with_graceful_shutdown(end)
                .await
        }
        Some(Listener::Socket(_file, listener)) => {
            axum::serve(listener, routes)
                .with_graceful_shutdown(end)
                .await
        }
    }
}

/// Serves the user, who needs no password.
async fn owner_at(
    at: Option<UnixListener>,
    routes: Router,
    stopping: Stopping,
) -> std::io::Result<()> {
    let Some(listener) = at else { return Ok(()) };
    axum::serve(listener, routes)
        .with_graceful_shutdown(begun(stopping.follow()))
        .await
}

/// Small messages leave at once, as from Node's servers. Otherwise the system holds one back until
/// the client has confirmed the message before it.
fn without_delay(listener: TcpListener) -> TapIo<TcpListener, fn(&mut TcpStream)> {
    listener.tap_io(|connection| {
        if let Err(error) = connection.set_nodelay(true) {
            tracing::warn!(%error, "small messages to a client may be late");
        }
    })
}

fn stop_on_signals(stopping: Stopping) -> anyhow::Result<()> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    tokio::spawn(async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
        stopping.begin(TerminalFate::End);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::serve::Listener;

    use super::*;

    #[tokio::test]
    async fn sends_small_messages_to_clients_at_once() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut listener = without_delay(listener);
        let _client = TcpStream::connect(address).await.unwrap();
        let (connection, _) = listener.accept().await;
        assert!(connection.nodelay().unwrap());
    }
}
