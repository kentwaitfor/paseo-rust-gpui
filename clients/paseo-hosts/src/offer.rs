//! What a daemon prints for pairing: `relay://`, `#connect=` and `#offer=`.

use serde_json::Value;
use url::Url;

use crate::Password;
use crate::address::first;
use crate::javascript::{decode_base64_url, decode_uri_component, trim};

const CONNECT: &str = "#connect=";
const OFFER: &str = "#offer=";

/// Whether a text looks like one. Reading it can still fail.
pub fn is_pairing_link(text: &str) -> bool {
    let text = trim(text);
    let scheme = text.get(..8).unwrap_or_default();
    scheme.eq_ignore_ascii_case("relay://") || text.contains(CONNECT) || text.contains(OFFER)
}

/// How to reach a daemon through a relay, and the key that proves it is that daemon.
#[derive(Clone, PartialEq, Eq)]
pub struct Offer {
    pub server_id: String,
    pub daemon_public_key: String,
    pub relay_endpoint: String,
    pub use_tls: Option<bool>,
    /// The way to the daemon in the relay, where that isn't its own id.
    pub route_id: Option<String>,
    /// The daemon only accepts connections with the newer protection.
    pub needs_protected: bool,
    pub password: Option<Password>,
}

/// Whoever has the link can pair, so it stays out of logs.
impl std::fmt::Debug for Offer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Offer").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Not a link for pairing")]
pub struct NotAnOffer;

impl std::str::FromStr for Offer {
    type Err = NotAnOffer;

    fn from_str(text: &str) -> Result<Self, NotAnOffer> {
        let text = trim(text);
        let read = if text.contains(OFFER) {
            from_offer(text)
        } else {
            from_uri(text)
        };
        read.ok_or(NotAnOffer)
    }
}

fn from_offer(text: &str) -> Option<Offer> {
    let (_, encoded) = text.split_once(OFFER)?;
    let bytes = decode_base64_url(trim(encoded))?;
    let json = std::str::from_utf8(&bytes).ok()?;
    let offer: Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let filled = |value: &Value| {
        let text = value.as_str().filter(|text| !text.is_empty());
        text.map(str::to_owned)
    };
    let relay = &offer["relay"];
    let route_id = match offer["v"].as_f64()? {
        2. => None,
        3. => Some(filled(&relay["routeId"]).filter(|route| is_route(route))?),
        _ => return None,
    };
    Some(Offer {
        server_id: filled(&offer["serverId"])?,
        daemon_public_key: filled(&offer["daemonPublicKeyB64"])?,
        relay_endpoint: filled(&relay["endpoint"])?,
        use_tls: match relay.get("useTls") {
            None => None,
            Some(value) => Some(value.as_bool()?),
        },
        route_id,
        needs_protected: is_protected(offer.get("minimumSecurityMode").map(Value::as_str))?,
        password: None,
    })
}

fn from_uri(text: &str) -> Option<Offer> {
    let url = match text.split_once(CONNECT) {
        Some((_, encoded)) => Url::parse(&decode_uri_component(encoded)?),
        None => Url::parse(text),
    };
    let url = url.ok().filter(|url| url.scheme() == "relay")?;
    let host = url.host_str().filter(|host| !host.is_empty())?;
    let port = url.port().filter(|port| *port > 0)?;
    if !url.username().is_empty() || url.password().is_some_and(|it| !it.is_empty()) {
        return None;
    }
    let server_id = decode_uri_component(url.path().get(1..).unwrap_or_default())?;
    if server_id.is_empty() || server_id.contains('/') {
        return None;
    }
    let mut routes = url.query_pairs().filter(|(name, _)| name == "route");
    let route_id = routes.next().map(|(_, route)| route.into_owned());
    if routes.next().is_some() || route_id.as_deref().is_some_and(|it| !is_route(it)) {
        return None;
    }
    let security = first(&url, "security");
    Some(Offer {
        server_id,
        daemon_public_key: first(&url, "key").filter(|key| !key.is_empty())?,
        relay_endpoint: format!("{host}:{port}"),
        use_tls: Some(first(&url, "ssl").as_deref() == Some("true")),
        route_id,
        needs_protected: is_protected(security.as_deref().map(Some))?,
        password: first(&url, "password").and_then(Password::new),
    })
}

/// Nothing for a protection that isn't known.
fn is_protected(mode: Option<Option<&str>>) -> Option<bool> {
    match mode {
        None => Some(false),
        Some(Some("protected")) => Some(true),
        Some(_) => None,
    }
}

fn is_route(text: &str) -> bool {
    text.strip_prefix("rt-").is_some_and(|rest| {
        rest.len() == 52
            && rest
                .bytes()
                .all(|it| matches!(it, b'a'..=b'z' | b'2'..=b'7'))
    })
}
