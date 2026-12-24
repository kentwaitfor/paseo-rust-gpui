//! What several connections of one client share.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::guard::Peer;
use super::rights::Rights;

/// A client, however many connections it has.
#[derive(Debug)]
pub struct Session {
    /// The name that the client gave itself.
    pub client: String,
    peer: Peer,
    rights: Mutex<Rights>,
}

impl Session {
    pub fn new(client: String, peer: Peer, rights: Rights) -> Self {
        Self {
            client,
            peer,
            rights: Mutex::new(rights),
        }
    }

    /// Of the user, for tests.
    #[cfg(test)]
    pub fn of(client: &str) -> Arc<Self> {
        Arc::new(Self::new(client.into(), Peer::Network, Rights::owner()))
    }

    /// Whether it came through the socket that only the user can open.
    pub fn is_local(&self) -> bool {
        self.peer == Peer::Owner
    }

    pub fn rights(&self) -> Rights {
        lock(&self.rights).clone()
    }
}

/// The clients that are connected.
#[derive(Default)]
pub struct Sessions(Mutex<Vec<Weak<Session>>>);

impl Sessions {
    /// Adds a connection to its client. The rights of the newest one count for all of them.
    pub fn join(&self, client: String, peer: Peer, rights: Rights) -> Arc<Session> {
        let mut all = lock(&self.0);
        all.retain(|session| session.strong_count() > 0);
        let same = |session: &Arc<Session>| session.client == client && session.peer == peer;
        if let Some(session) = all.iter().filter_map(Weak::upgrade).find(same) {
            *lock(&session.rights) = rights;
            return session;
        }
        let session = Arc::new(Session::new(client, peer, rights));
        all.push(Arc::downgrade(&session));
        session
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

    #[test]
    fn connections_of_one_client_have_the_rights_of_the_newest() {
        let sessions = Sessions::default();
        let few = Rights::owner().limited_to(&[Permission::DaemonRead]);
        let first = sessions.join("a".into(), Peer::Network, Rights::owner());
        let other = sessions.join("b".into(), Peer::Network, Rights::owner());
        let local = sessions.join("a".into(), Peer::Owner, Rights::owner());
        sessions.join("a".into(), Peer::Network, few.clone());
        assert_eq!(first.rights(), few);
        assert_eq!(
            (other.rights(), local.rights()),
            (Rights::owner(), Rights::owner())
        );
    }
}
