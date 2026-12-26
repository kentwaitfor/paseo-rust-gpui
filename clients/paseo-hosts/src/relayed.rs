//! A way to a daemon through a relay, and what to ask before one is trusted.

use std::fmt;

use serde_json::{Value, json};

use crate::javascript::trim;
use crate::{Endpoint, Offer, ServerId};

/// The public key of a daemon, as its pairing links write it.
#[derive(Clone, PartialEq, Eq)]
pub struct DaemonKey(String);

/// Whoever knows it can pair, so it stays out of logs.
impl fmt::Debug for DaemonKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DaemonKey(hidden)")
    }
}

impl DaemonKey {
    pub fn new(text: &str) -> Option<Self> {
        let text = trim(text);
        (!text.is_empty()).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// What a person can compare with the key that the daemon shows. Of a long key these are only
    /// both ends.
    pub fn fingerprint(&self) -> String {
        let is_shown = |it: &char| it.is_ascii_alphanumeric();
        let shown: Vec<char> = self.0.chars().filter(is_shown).collect();
        let groups = |part: &[char]| {
            let groups = part.chunks(4).map(String::from_iter);
            groups.collect::<Vec<_>>().join(" ")
        };
        match shown.as_slice() {
            short if short.len() <= 16 => groups(short),
            long => format!(
                "{} … {}",
                groups(&long[..8]),
                groups(&long[long.len() - 8..])
            ),
        }
    }
}

/// What a daemon is called at a relay, where that isn't its own id. It hides that id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayRoute(String);

impl RelayRoute {
    pub fn new(text: &str) -> Option<Self> {
        let rest = text.strip_prefix("rt-")?;
        let fits = |it: u8| matches!(it, b'a'..=b'z' | b'2'..=b'7');
        (rest.len() == 52 && rest.bytes().all(fits)).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A relay where a daemon waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relayed {
    pub endpoint: Endpoint,
    /// Older versions didn't keep it.
    pub use_tls: Option<bool>,
    pub key: DaemonKey,
    pub route: Option<RelayRoute>,
    /// Whether this daemon is known to have the newer encryption. An offer of the older one can only
    /// come from somebody in between.
    pub is_protected: bool,
}

impl Relayed {
    pub fn uses_tls(&self) -> bool {
        self.use_tls.unwrap_or(self.endpoint.port() == 443)
    }

    /// What the relay calls this daemon.
    pub fn place<'a>(&'a self, daemon: &'a ServerId) -> &'a str {
        let route = self.route.as_ref();
        route.map_or(daemon.as_str(), RelayRoute::as_str)
    }

    /// Whether both lead to the same daemon over the same relay. How well it is known is no part of
    /// that.
    pub(crate) fn is_same_way(&self, other: &Self) -> bool {
        let is_protected = other.is_protected;
        Self {
            is_protected,
            ..self.clone()
        } == *other
    }

    pub(crate) fn id(&self) -> String {
        let scheme = if self.use_tls == Some(true) {
            "wss:"
        } else {
            ""
        };
        format!("relay:{scheme}{}", self.endpoint)
    }

    pub(crate) fn to_value(&self) -> Value {
        let mut value = json!({
            "id": self.id(),
            "type": "relay",
            "relayEndpoint": self.endpoint.to_string(),
            "daemonPublicKeyB64": self.key.0,
        });
        if let Some(use_tls) = self.use_tls {
            value["useTls"] = use_tls.into();
        }
        if let Some(route) = &self.route {
            value["routeId"] = route.0.clone().into();
        }
        if self.is_protected {
            value["minimumSecurityMode"] = "protected".into();
        }
        value
    }
}

impl From<&Offer> for Relayed {
    fn from(offer: &Offer) -> Self {
        let Offer {
            endpoint,
            use_tls,
            key,
            route,
            needs_protected,
            ..
        } = offer.clone();
        Self {
            use_tls: Some(use_tls.unwrap_or(endpoint.port() == 443)),
            endpoint,
            key,
            route,
            is_protected: needs_protected,
        }
    }
}

/// A pairing link leads to something that the app doesn't know yet, so the user has to agree first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub server_id: ServerId,
    /// Of the key in the link.
    pub fingerprint: String,
    pub relay: Endpoint,
    pub about: About,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    NewHost,
    /// A known host gets another way.
    ChangedConnection {
        label: String,
    },
    /// It says that it is a known host, but has another key.
    KeyChanged {
        label: String,
        /// Of the key that is kept.
        fingerprint: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fingerprint_shows_the_ends_of_a_key() {
        let of = |key: &str| DaemonKey::new(key).unwrap().fingerprint();
        assert_eq!(of(" ab+cd/ef= "), "abcd ef");
        assert_eq!(of("0123456789abcdef"), "0123 4567 89ab cdef");
        assert_eq!(of("0123456789abcdefg"), "0123 4567 … 9abc defg");
        assert_eq!(DaemonKey::new(" "), None);
    }

    #[test]
    fn a_route_has_its_own_form() {
        assert!(RelayRoute::new(&format!("rt-{}", "a2".repeat(26))).is_some());
        for wrong in ["", "rt-", "rt-a2", "srv_one", &"a".repeat(55)] {
            assert_eq!(RelayRoute::new(wrong), None, "{wrong}");
        }
    }
}
