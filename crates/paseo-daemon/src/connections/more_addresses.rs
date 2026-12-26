//! Network addresses besides the main one. They can change while the daemon runs, and one that
//! cannot be opened yet is tried again and again.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Extension;
use indexmap::IndexMap;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, Notify, watch};

use super::{Daemon, Peer, routes};
use crate::adapters::listening::{Extra, without_delay};
use crate::lifecycle::begun;

const AGAIN: Duration = Duration::from_secs(2);
/// How long the connections of an address stay after the user took it away. The request that did
/// that may have come over one of them.
const LAST_ANSWER: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Trying,
    /// It is tried again soon.
    Waiting,
    Listening,
}

#[derive(Default)]
pub struct MoreAddresses {
    /// There are none next to a socket.
    are_possible: bool,
    open: Mutex<IndexMap<Extra, Open>>,
}

/// An address that the daemon uses, or tries to. That ends when this is dropped.
struct Open {
    state: watch::Receiver<State>,
    again: Arc<Notify>,
    _end: watch::Sender<()>,
}

impl Open {
    fn new(daemon: Arc<Daemon>, address: Extra) -> Self {
        let (tell, state) = watch::channel(State::Trying);
        let (end, ended) = watch::channel(());
        let again = Arc::new(Notify::new());
        tokio::spawn(keep(
            daemon,
            address,
            tell,
            Arc::clone(&again),
            Ended(ended),
        ));
        Self {
            state,
            again,
            _end: end,
        }
    }

    /// Whether it is open, once that is known.
    async fn settled(&self) -> State {
        let mut state = self.state.clone();
        let settled = state.wait_for(|state| *state != State::Trying).await;
        // It is only gone while the daemon stops.
        settled.map_or(State::Waiting, |state| *state)
    }
}

/// Tells the connections of an address that the user took it away.
#[derive(Clone)]
pub struct Ended(watch::Receiver<()>);

impl Ended {
    async fn comes(mut self) {
        while self.0.changed().await.is_ok() {}
    }

    /// Completes when a connection has to be gone.
    pub async fn over(self) {
        self.comes().await;
        tokio::time::sleep(LAST_ANSWER).await;
    }
}

impl MoreAddresses {
    /// `are_possible` is whether the main address belongs to the network too.
    pub fn new(are_possible: bool) -> Self {
        Self {
            are_possible,
            open: Mutex::default(),
        }
    }

    /// Listens at these, and at no others besides the main one. `false` if nothing changed.
    pub async fn follow(&self, daemon: &Arc<Daemon>, mut addresses: Vec<Extra>) -> bool {
        if !self.are_possible {
            addresses.clear();
        }
        let mut open = self.open.lock().await;
        let is_different = !open.keys().eq(&addresses);
        open.retain(|address, _| addresses.contains(address));
        for address in addresses {
            open.entry(address)
                .or_insert_with_key(|address| Open::new(Arc::clone(daemon), address.clone()));
        }
        for one in open.values() {
            one.settled().await;
        }
        is_different
    }

    /// Whether the daemon listens at each one. Those where it does not are tried again first.
    pub async fn look(&self) -> Vec<(String, State)> {
        let open = self.open.lock().await;
        let mut states = Vec::new();
        for (address, one) in open.iter() {
            let mut state = one.state.clone();
            if *state.borrow_and_update() == State::Waiting {
                one.again.notify_one();
                // Each try tells twice: that it begins, and how it ended.
                let _ = state.changed().await;
            }
            states.push((address.to_string(), one.settled().await));
        }
        states
    }
}

async fn keep(
    daemon: Arc<Daemon>,
    address: Extra,
    tell: watch::Sender<State>,
    again: Arc<Notify>,
    ended: Ended,
) {
    let end = {
        let (ended, stopping) = (ended.clone(), daemon.stopping.follow());
        || async move {
            tokio::select! {
                () = ended.comes() => {}
                () = begun(stopping) => {}
            }
        }
    };
    let listener = tokio::select! {
        listener = opened(&address, &tell, &again) => listener,
        () = end.clone()() => return,
    };
    let routes = routes(daemon)
        .layer(Extension(Peer::Network))
        .layer(Extension(ended));
    let routes = routes.into_make_service_with_connect_info::<SocketAddr>();
    let serve = axum::serve(without_delay(listener), routes).with_graceful_shutdown(end());
    if let Err(error) = serve.await {
        tracing::warn!(%address, %error, "an address does not work any more");
    }
}

async fn opened(address: &Extra, tell: &watch::Sender<State>, again: &Notify) -> TcpListener {
    loop {
        match address.open().await {
            Ok(listener) => {
                tell.send_replace(State::Listening);
                return listener;
            }
            Err(error) => tracing::debug!(%address, %error, "an address cannot be opened yet"),
        }
        tell.send_replace(State::Waiting);
        let _ = tokio::time::timeout(AGAIN, again.notified()).await;
        tell.send_replace(State::Trying);
    }
}
