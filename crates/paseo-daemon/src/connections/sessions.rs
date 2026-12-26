//! The clients that are connected, and what several connections of one client share.

use std::net::IpAddr;
use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use paseo_protocol::{HelloClientInfo, WSClientType};
use uuid::Uuid;

use super::describe::Standings;
use super::guard::Peer;
use super::rights::Rights;
use crate::updates::{Update, Updates};

/// A client that lost its connection stays in the list for this long. It often comes back.
const PATIENCE: Duration = Duration::from_secs(90);
/// Clients that come and go at the same time are one piece of news.
const TOGETHER: Duration = Duration::from_millis(100);

/// How a client showed that it may come in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proof {
    /// It came through the socket that only the user can open.
    OwnerSocket,
    /// The password was in a header.
    Header,
    /// The password was in the first message.
    Hello,
    /// The daemon has no password.
    None,
}

/// What a connection says and shows about its client.
#[derive(Debug, Clone)]
pub struct Visit {
    pub rights: Rights,
    pub kind: WSClientType,
    pub info: Option<HelloClientInfo>,
    pub app_version: Option<String>,
    pub proof: Proof,
    pub user_agent: Option<String>,
    /// `None` if it did not come over a network.
    pub address: Option<IpAddr>,
    pub over_relay: bool,
}

/// A client, however many connections it has.
#[derive(Debug)]
pub struct Session {
    pub id: String,
    /// The name that the client gave itself.
    pub client: String,
    pub since: String,
    peer: Peer,
    /// What it saw of the workspaces.
    pub standings: Standings,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    visit: Visit,
    connections: usize,
    /// How often the client came. This tells whether it came back while somebody waited for it.
    visits: u64,
}

impl Session {
    fn new(client: String, peer: Peer, visit: Visit) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            client,
            since: format!("{:.3}", jiff::Timestamp::now()),
            peer,
            standings: Standings::default(),
            state: Mutex::new(State {
                visit,
                connections: 0,
                visits: 0,
            }),
        }
    }

    /// Of the user, for tests.
    #[cfg(test)]
    pub fn of(client: &str) -> Arc<Self> {
        Arc::new(Self::new(client.into(), Peer::Network, Visit::of_owner()))
    }

    /// Whether it came through the socket that only the user can open.
    pub fn is_local(&self) -> bool {
        self.peer == Peer::Owner
    }

    pub fn rights(&self) -> Rights {
        lock(&self.state).visit.rights.clone()
    }

    /// What is known of the client, and how many connections it has now.
    pub fn seen(&self) -> (Visit, usize) {
        let state = lock(&self.state);
        (state.visit.clone(), state.connections)
    }

    /// The newest connection counts for all of them. It may leave out what is known already.
    fn arrive(&self, mut visit: Visit) {
        let mut state = lock(&self.state);
        let known = &state.visit;
        visit.info = visit.info.or_else(|| known.info.clone());
        let version = visit.app_version.filter(|version| !version.is_empty());
        visit.app_version = version.or_else(|| known.app_version.clone());
        state.visit = visit;
        state.connections += 1;
        state.visits += 1;
    }
}

/// The clients in the order in which they came.
#[derive(Clone)]
pub struct Sessions(Arc<Known>);

struct Known {
    all: Mutex<Vec<Arc<Session>>>,
    updates: Arc<Updates>,
    /// Whether news is on its way already.
    telling: Mutex<bool>,
}

/// One connection of a client. It ends when this is dropped.
pub struct Connection {
    session: Arc<Session>,
    sessions: Sessions,
}

impl Deref for Connection {
    type Target = Arc<Session>;

    fn deref(&self) -> &Self::Target {
        &self.session
    }
}

impl Sessions {
    pub fn new(updates: Arc<Updates>) -> Self {
        Self(Arc::new(Known {
            all: Mutex::default(),
            updates,
            telling: Mutex::default(),
        }))
    }

    /// Adds a connection to its client.
    pub fn join(&self, client: String, peer: Peer, visit: Visit) -> Connection {
        let session = {
            let mut all = lock(&self.0.all);
            let same = |session: &&Arc<Session>| session.client == client && session.peer == peer;
            let known = all.iter().find(same).cloned();
            let session = known.unwrap_or_else(|| {
                let session = Arc::new(Session::new(client, peer, visit.clone()));
                all.push(Arc::clone(&session));
                session
            });
            // The list stays locked until here, so that nobody takes the client off it meanwhile.
            session.arrive(visit);
            session
        };
        self.tell();
        Connection {
            session,
            sessions: self.clone(),
        }
    }

    pub fn all(&self) -> Vec<Arc<Session>> {
        lock(&self.0.all).clone()
    }

    /// Takes everybody off the list who came over a network, except the client with the session `except`.
    /// Returns how many there were.
    pub fn cut_off(&self, except: Option<&str>) -> usize {
        let mut all = lock(&self.0.all);
        let before = all.len();
        all.retain(|session| session.is_local() || Some(&*session.id) == except);
        let gone = before - all.len();
        drop(all);
        self.tell();
        gone
    }

    /// Tells everybody soon that the list is not as before.
    fn tell(&self) {
        let mut telling = lock(&self.0.telling);
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        if std::mem::replace(&mut *telling, true) {
            return;
        }
        let known = Arc::clone(&self.0);
        runtime.spawn(async move {
            tokio::time::sleep(TOGETHER).await;
            *lock(&known.telling) = false;
            known.updates.publish(Update::Clients);
        });
    }

    /// Takes a client off the list, unless it came back since.
    fn forget(&self, gone: &Arc<Session>, visits: u64) {
        let mut all = lock(&self.0.all);
        let before = all.len();
        all.retain(|session| {
            let state = lock(&session.state);
            !Arc::ptr_eq(session, gone) || state.connections > 0 || state.visits != visits
        });
        if all.len() < before {
            self.tell();
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let left = {
            let mut state = lock(&self.session.state);
            state.connections -= 1;
            (state.connections == 0).then_some(state.visits)
        };
        self.sessions.tell();
        let (Some(visits), Ok(runtime)) = (left, tokio::runtime::Handle::try_current()) else {
            return;
        };
        let (sessions, session) = (self.sessions.clone(), Arc::clone(&self.session));
        runtime.spawn(async move {
            tokio::time::sleep(PATIENCE).await;
            sessions.forget(&session, visits);
        });
    }
}

#[cfg(test)]
impl Visit {
    pub fn of_owner() -> Self {
        Self {
            rights: Rights::owner(),
            kind: WSClientType::Browser,
            info: None,
            app_version: None,
            proof: Proof::None,
            user_agent: None,
            address: None,
            over_relay: false,
        }
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change is a single step, so the value is whole after a panic.
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use paseo_protocol::DaemonPermission as Permission;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn connections_of_one_client_have_the_rights_of_the_newest() {
        let sessions = Sessions::new(Arc::default());
        let few = Rights::owner().limited_to(&[Permission::DaemonRead]);
        let join = |name: &str, peer, visit| sessions.join(name.into(), peer, visit);
        let mut named = Visit::of_owner();
        named.app_version = Some("1".into());
        let first = join("a", Peer::Network, named);
        let other = join("b", Peer::Network, Visit::of_owner());
        let local = join("a", Peer::Owner, Visit::of_owner());
        let mut less = Visit::of_owner();
        less.rights = few.clone();
        let _second = join("a", Peer::Network, less);
        assert_eq!(first.rights(), few);
        assert_eq!(
            (other.rights(), local.rights()),
            (Rights::owner(), Rights::owner())
        );
        let (seen, connections) = first.seen();
        assert_eq!((seen.app_version.as_deref(), connections), (Some("1"), 2));
    }

    #[tokio::test]
    async fn a_new_password_leaves_the_user_and_whoever_set_it() {
        let sessions = Sessions::new(Arc::default());
        let join = |name: &str, peer| sessions.join(name.into(), peer, Visit::of_owner());
        let _local = join("a", Peer::Owner);
        let setter = join("a", Peer::Network);
        let other = join("b", Peer::Network);
        drop(join("c", Peer::Network));
        assert_eq!(sessions.cut_off(Some(&setter.id)), 2);
        assert_eq!(sessions.all().len(), 2);
        // It is a new client when it comes back.
        assert_ne!(join("b", Peer::Network).id, other.id);
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_may_come_back_before_it_is_forgotten() {
        let updates = Arc::new(Updates::default());
        let news = Arc::new(AtomicUsize::new(0));
        let heard = Arc::clone(&news);
        updates.listen(move |_| {
            heard.fetch_add(1, Ordering::Relaxed);
            true
        });
        let sessions = Sessions::new(updates);
        let join = || sessions.join("a".into(), Peer::Network, Visit::of_owner());
        let first = join();
        let id = first.id.clone();
        drop(first);
        tokio::time::sleep(PATIENCE / 2).await;
        assert_eq!(news.load(Ordering::Relaxed), 1);
        assert_eq!(sessions.all()[0].seen().1, 0);
        drop(join());
        tokio::time::sleep(PATIENCE * 2 / 3).await;
        assert_eq!(sessions.all()[0].id, id);
        tokio::time::sleep(PATIENCE).await;
        assert!(sessions.all().is_empty());
        assert_eq!(news.load(Ordering::Relaxed), 3);
    }
}
