//! Lets clients in that are somewhere else. The daemon connects to a relay and waits there. For each
//! client that comes, the relay asks for one more connection, and what goes over that one is
//! encrypted between the client and the daemon.

mod line;
mod sealed;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context;
use futures_util::{SinkExt, StreamExt};
use paseo_protocol::DaemonGetStatusResponsePayloadRelay;
use paseo_relay::{Channel, Close, DaemonKeys, accept};
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

use self::line::{Ending, Farewell, Service};
use self::sealed::SealedSocket;
use super::{CutOff, Daemon, Origin, Peer, serve, wire};
use crate::adapters::relay_socket::{self, RelaySocket};
use crate::config::{RelayPlace, RelaySettings};
use crate::lifecycle::begun;

/// How long a client may take for its first message.
const GREETING_LIMIT: Duration = Duration::from_secs(15);
/// The part of Paseo's protocol for relays that both sides speak now.
const VERSION: &str = "2";

pub struct Relay {
    own: RelayPlace,
    public: RelayPlace,
    keys: DaemonKeys,
    /// The connection ends when this is dropped. `None` while the relay is off.
    on: Mutex<Option<oneshot::Sender<()>>>,
}

impl Relay {
    pub fn new(settings: RelaySettings, keys: DaemonKeys) -> Self {
        Self {
            own: settings.own,
            public: settings.public,
            keys,
            on: Mutex::default(),
        }
    }

    /// Connects or disconnects, as the settings say now.
    pub fn follow(daemon: &Arc<Daemon>) -> anyhow::Result<()> {
        let relay = &daemon.relay;
        let mut on = relay.on.lock().unwrap_or_else(PoisonError::into_inner);
        if !daemon.settings.wants_relay() {
            *on = None;
            return Ok(());
        }
        if on.is_none() {
            let id = &daemon.identity.server_id;
            let address = address(&relay.own, id).context("the relay's address is wrong")?;
            let (keep, off) = oneshot::channel();
            *on = Some(keep);
            let stopping = daemon.stopping.follow();
            let door = Door {
                daemon: Arc::clone(daemon),
                address,
            };
            tokio::spawn(async move {
                let ending = async {
                    tokio::select! {
                        _ = off => Ending::Off,
                        () = begun(stopping) => Ending::Stop,
                    }
                };
                line::keep(&door, ending).await;
            });
        }
        Ok(())
    }

    pub fn status(&self) -> DaemonGetStatusResponsePayloadRelay {
        let on = self.on.lock().unwrap_or_else(PoisonError::into_inner);
        DaemonGetStatusResponsePayloadRelay {
            enabled: on.is_some(),
            endpoint: self.own.endpoint.clone(),
            public_endpoint: self.public.endpoint.clone(),
            use_tls: self.own.use_tls,
            public_use_tls: self.public.use_tls,
        }
    }
}

/// Where a daemon waits for its clients.
fn address(place: &RelayPlace, server_id: &str) -> anyhow::Result<Url> {
    let scheme = if place.use_tls { "wss" } else { "ws" };
    let endpoint = place.endpoint.trim();
    let port = endpoint.rsplit_once(':').map(|(_, port)| port);
    let port = port.and_then(|port| port.parse::<u16>().ok());
    port.filter(|port| *port > 0)
        .context("Invalid host:port (expected localhost:6767)")?;
    let mut url = Url::parse(&format!("{scheme}://{endpoint}/ws"))?;
    url.query_pairs_mut()
        .append_pair("serverId", server_id)
        .append_pair("role", "server")
        .append_pair("v", VERSION);
    Ok(url)
}

struct Door {
    daemon: Arc<Daemon>,
    address: Url,
}

impl Service for Door {
    type Line = RelaySocket;

    async fn call(&self) -> anyhow::Result<RelaySocket> {
        relay_socket::dial(&self.address, wire::LARGEST).await
    }

    fn receive(
        &self,
        client: String,
        farewell: oneshot::Receiver<Farewell>,
    ) -> impl Future<Output = ()> + Send + 'static {
        let daemon = Arc::clone(&self.daemon);
        let mut address = self.address.clone();
        address
            .query_pairs_mut()
            .append_pair("connectionId", &client);
        async move {
            // The daemon's stop waits for this, so that the client still gets its last answers.
            let stopping = daemon.stopping.follow();
            if stopping.borrow().is_some() {
                return;
            }
            let Some(socket) = open(&daemon.relay.keys, &address, &client, farewell).await else {
                return;
            };
            let origin = Origin {
                peer: Peer::Network,
                address: None,
                over_relay: true,
                user_agent: None,
            };
            let cut = CutOff::new(&daemon, Peer::Network);
            let served = serve(&daemon, socket, origin, None, cut, stopping).await;
            if let Err(error) = served {
                tracing::debug!(%error, client, "connection over the relay lost");
            }
            tracing::info!(client, "a client left the relay");
        }
    }
}

/// `None` if the connection ended before the client could say anything.
async fn open(
    keys: &DaemonKeys,
    address: &Url,
    client: &str,
    mut farewell: oneshot::Receiver<Farewell>,
) -> Option<SealedSocket<RelaySocket>> {
    let dialed = tokio::select! {
        _ = &mut farewell => return None,
        dialed = relay_socket::dial(address, wire::LARGEST) => dialed,
    };
    let mut socket = dialed
        .inspect_err(|error| {
            tracing::warn!(client, "cannot take a client from the relay: {error:#}");
        })
        .ok()?;
    let greeting = tokio::select! {
        farewell = &mut farewell => {
            let _ = socket.send(sealed::close(farewell.ok())).await;
            return None;
        }
        greeting = tokio::time::timeout(GREETING_LIMIT, greet(&mut socket, keys)) => greeting,
    };
    match greeting {
        Ok(Ok(channel)) => {
            tracing::info!(client, "a client came through the relay");
            Some(SealedSocket::new(socket, channel, farewell))
        }
        Ok(Err(Some(close))) => {
            tracing::warn!(client, reason = close.reason, "a client is refused");
            let _ = socket.send(sealed::close(Some(close))).await;
            None
        }
        Ok(Err(None)) => None,
        Err(_) => {
            tracing::warn!(client, "a client from the relay did not say hello in time");
            None
        }
    }
}

/// Agrees on the keys. The error is `None` if the client is gone.
async fn greet(socket: &mut RelaySocket, keys: &DaemonKeys) -> Result<Channel, Option<Close>> {
    while let Some(Ok(message)) = socket.next().await {
        let Some(hello) = sealed::frame(message) else {
            continue;
        };
        let accepted = accept(keys, &hello, rand::fill);
        let (channel, ready) = accepted.map_err(|refused| Some(refused.close_by_daemon()))?;
        socket.send(Message::text(ready)).await.map_err(|_| None)?;
        return Ok(channel);
    }
    Err(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(endpoint: &str, use_tls: bool) -> RelayPlace {
        RelayPlace {
            endpoint: endpoint.into(),
            use_tls,
        }
    }

    #[test]
    fn a_daemon_waits_at_its_id() {
        let of = |endpoint, tls| address(&place(endpoint, tls), "srv_a b").map(String::from);
        assert_eq!(
            of("relay.example:443", true).unwrap(),
            "wss://relay.example/ws?serverId=srv_a+b&role=server&v=2"
        );
        assert_eq!(
            of("[::1]:9", false).unwrap(),
            "ws://[::1]:9/ws?serverId=srv_a+b&role=server&v=2"
        );
        for wrong in [
            "",
            "relay.example",
            "relay.example:x",
            "relay.example:0",
            "::1",
        ] {
            assert!(of(wrong, true).is_err(), "{wrong}");
        }
    }
}
