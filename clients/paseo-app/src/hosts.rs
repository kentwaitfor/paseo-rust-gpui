//! The daemons that the app knows, kept as Paseo keeps them. All windows share one list.

use std::rc::Rc;

use gpui::Context;
use jiff::Timestamp;
use paseo_hosts::{
    Connection, Host, Offer, Password, Question, REGISTRY, Registry, ServerId, UNREADABLE_REGISTRY,
};
use paseo_ui::storage::Storage;

use crate::say;

/// Where to reach a daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Destination {
    /// Nothing if nobody knows yet who is there.
    pub(crate) server: Option<ServerId>,
    pub(crate) connection: Connection,
    pub(crate) password: Option<Password>,
}

impl From<&Host> for Destination {
    fn from(host: &Host) -> Self {
        Self {
            server: Some(host.server_id().clone()),
            connection: host.preferred().clone(),
            password: host.password().cloned(),
        }
    }
}

impl From<Connection> for Destination {
    fn from(connection: Connection) -> Self {
        Self {
            server: None,
            connection,
            password: None,
        }
    }
}

pub(crate) struct Hosts {
    storage: Rc<dyn Storage>,
    registry: Registry,
}

impl Hosts {
    pub(crate) fn open(storage: Rc<dyn Storage>) -> Self {
        let kept = storage.read(REGISTRY);
        let registry = kept.map(|text| {
            Registry::read(&text, &now()).unwrap_or_else(|_| {
                say("The list of hosts can't be read. It stays beside the new one.");
                storage.write(UNREADABLE_REGISTRY, &text);
                Registry::default()
            })
        });
        Self {
            registry: registry.unwrap_or_default(),
            storage,
        }
    }

    pub(crate) fn all(&self) -> &[Host] {
        self.registry.hosts()
    }

    pub(crate) fn ids(&self) -> Vec<String> {
        let ids = self.all().iter().map(|host| host.server_id().as_str());
        ids.map(str::to_owned).collect()
    }

    pub(crate) fn find(&self, server_id: &str) -> Option<&Host> {
        let mut hosts = self.all().iter();
        hosts.find(|host| host.server_id().as_str() == server_id)
    }

    /// The host that was reached at this address before.
    pub(crate) fn at(&self, connection: &Connection) -> Option<&Host> {
        self.registry.host_at(connection)
    }

    /// Where to look for daemons at the start: at every known host, and at the nearest if it is not
    /// known that `last` was used last.
    pub(crate) fn places(
        &self,
        nearest: Option<Connection>,
        last: Option<&str>,
    ) -> Vec<Destination> {
        let last = last.and_then(|last| self.find(last));
        let known = self.all().iter().map(Destination::from);
        let nearest =
            nearest.filter(|place| last.is_none() && self.registry.host_at(place).is_none());
        known.chain(nearest.map(Destination::from)).collect()
    }

    /// The kinds of the ways to a host that this app can't use.
    pub(crate) fn unread_ways(&self, id: &ServerId) -> impl Iterator<Item = &str> {
        self.registry.unread_ways(id)
    }

    /// What to ask before `offer` may be followed.
    pub(crate) fn question(&self, offer: &Offer) -> Option<Question> {
        self.registry.question(offer)
    }

    pub(crate) fn password_for(&self, offer: &Offer) -> Option<&Password> {
        self.registry.password_for(offer)
    }

    /// What nobody else should read.
    pub(crate) fn secrets(&self) -> Vec<String> {
        self.registry.secrets()
    }

    /// Every window hears of it.
    pub(crate) fn change(
        &mut self,
        change: impl FnOnce(&mut Registry, &str),
        cx: &mut Context<Self>,
    ) {
        if self.edit(change) {
            cx.notify();
        }
    }

    /// Whether there is something new.
    fn edit(&mut self, change: impl FnOnce(&mut Registry, &str)) -> bool {
        let before = self.registry.clone();
        change(&mut self.registry, &now());
        let is_new = self.registry != before;
        if is_new {
            self.storage.write(REGISTRY, &self.registry.to_text());
        }
        is_new
    }
}

/// As JavaScript writes it.
pub(crate) fn now() -> String {
    Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

#[cfg(test)]
mod tests {
    use paseo_hosts::{Direct, Endpoint, Reached};
    use paseo_ui::storage::Memory;

    use super::*;

    fn at(text: &str) -> Connection {
        Connection::Tcp(Direct {
            endpoint: Endpoint::read(text).unwrap(),
            use_tls: false,
        })
    }

    fn reached(id: &str, place: &str, password: Option<&str>) -> Reached {
        Reached {
            server_id: ServerId::new(id).unwrap(),
            label: None,
            connection: at(place),
            password: password.and_then(Password::new),
        }
    }

    #[test]
    fn a_host_is_there_at_the_next_start() {
        let storage: Rc<dyn Storage> = Rc::new(Memory::default());
        let mut hosts = Hosts::open(storage.clone());
        assert_eq!(hosts.places(Some(at("box:1")), None), [at("box:1").into()]);
        hosts.edit(|hosts, now| hosts.keep(reached("one", "box:1", Some("made up")), now));
        hosts.edit(|hosts, now| hosts.keep(reached("two", "127.0.0.1:2", None), now));

        let hosts = Hosts::open(storage);
        let place = |id: &str, place: &str, password: Option<&str>| {
            let Reached {
                server_id,
                connection,
                password,
                ..
            } = reached(id, place, password);
            Destination {
                server: Some(server_id),
                connection,
                password,
            }
        };
        let one = place("one", "box:1", Some("made up"));
        let two = place("two", "localhost:2", None);
        let near = at("127.0.0.1:2");
        assert_eq!(
            hosts.places(Some(near.clone()), None),
            [one.clone(), two.clone()]
        );
        let near = Some(at("127.0.0.1:3"));
        assert_eq!(
            hosts.places(near.clone(), Some("one")),
            [one.clone(), two.clone()]
        );
        let all = [one, two, at("127.0.0.1:3").into()];
        assert_eq!(hosts.places(near, Some("gone")), all);
    }

    #[test]
    fn a_list_that_cannot_be_read_is_not_lost() {
        let storage: Rc<dyn Storage> = Rc::new(Memory::default());
        storage.write(REGISTRY, "{");
        let mut hosts = Hosts::open(storage.clone());
        hosts.edit(|hosts, now| hosts.keep(reached("one", "box:1", None), now));
        assert_eq!(storage.read(UNREADABLE_REGISTRY).as_deref(), Some("{"));
        let kept = storage.read(REGISTRY).unwrap();
        assert!(Registry::read(&kept, &now()).is_ok());
    }
}
