//! The daemons that the app knows, kept as Paseo keeps them.

use std::rc::Rc;

use jiff::Timestamp;
use paseo_hosts::{Direct, Host, Password, REGISTRY, Reached, Registry, UNREADABLE_REGISTRY};
use paseo_ui::storage::Storage;

use crate::say;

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

    /// Where to look for a daemon at the start: only at the host of the workspace that was open
    /// last, or else at every known one and at the nearest.
    pub(crate) fn places(
        &self,
        nearest: Option<Direct>,
        last: Option<&str>,
    ) -> Vec<(Direct, Option<Password>)> {
        let hosts = self.registry.hosts();
        let last = hosts
            .iter()
            .find(|host| Some(host.server_id().as_str()) == last);
        let known = last.map_or(hosts, std::slice::from_ref).iter();
        let known = known.map(|host| (host.preferred().clone(), host.password().cloned()));
        let nearest =
            nearest.filter(|place| last.is_none() && self.registry.host_at(place).is_none());
        known.chain(nearest.map(|place| (place, None))).collect()
    }

    /// What the user knows the daemon at this address as.
    pub(crate) fn label(&self, connection: &Direct) -> Option<&str> {
        self.registry.host_at(connection).map(Host::label)
    }

    pub(crate) fn keep(&mut self, reached: Reached) {
        let before = self.registry.clone();
        self.registry.keep(reached, &now());
        if self.registry != before {
            self.storage.write(REGISTRY, &self.registry.to_text());
        }
    }
}

/// As JavaScript writes it.
fn now() -> String {
    Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

#[cfg(test)]
mod tests {
    use paseo_hosts::{Endpoint, ServerId};
    use paseo_ui::storage::Memory;

    use super::*;

    fn at(text: &str) -> Direct {
        Direct {
            endpoint: Endpoint::read(text).unwrap(),
            use_tls: false,
        }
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
        assert_eq!(hosts.places(Some(at("box:1")), None), [(at("box:1"), None)]);
        hosts.keep(reached("one", "box:1", Some("made up")));
        hosts.keep(reached("two", "127.0.0.1:2", None));

        let hosts = Hosts::open(storage);
        let one = (at("box:1"), Password::new("made up"));
        let two = (at("localhost:2"), None);
        let near = at("127.0.0.1:2");
        assert_eq!(
            hosts.places(Some(near.clone()), None),
            [one.clone(), two.clone()]
        );
        let near = Some(at("127.0.0.1:3"));
        assert_eq!(
            hosts.places(near.clone(), Some("one")),
            std::slice::from_ref(&one)
        );
        let all = [one, two, (at("127.0.0.1:3"), None)];
        assert_eq!(hosts.places(near, Some("gone")), all);
    }

    #[test]
    fn a_list_that_cannot_be_read_is_not_lost() {
        let storage: Rc<dyn Storage> = Rc::new(Memory::default());
        storage.write(REGISTRY, "{");
        let mut hosts = Hosts::open(storage.clone());
        hosts.keep(reached("one", "box:1", None));
        assert_eq!(storage.read(UNREADABLE_REGISTRY).as_deref(), Some("{"));
        let kept = storage.read(REGISTRY).unwrap();
        assert!(Registry::read(&kept, &now()).is_ok());
    }
}
