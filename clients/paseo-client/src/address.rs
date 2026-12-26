//! Where a daemon listens.

use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

pub use paseo_relay::PublicKey;
use url::{Host, Url};

/// The address of a daemon's WebSocket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    url: Url,
    way: Way,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Way {
    Network,
    /// Past every network.
    Socket(PathBuf),
    /// Everything goes to the owner of this key, and nobody between can read it.
    Relay(PublicKey),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Not the address of a WebSocket: {0}")]
pub struct NotAnAddress(String);

impl std::str::FromStr for Address {
    type Err = NotAnAddress;

    fn from_str(text: &str) -> Result<Self, NotAnAddress> {
        let url = Url::parse(text).map_err(|_| NotAnAddress(text.into()))?;
        let fits = matches!(url.scheme(), "ws" | "wss") && url.has_host();
        fits.then_some(Self {
            url,
            way: Way::Network,
        })
        .ok_or_else(|| NotAnAddress(text.into()))
    }
}

impl Address {
    /// The daemon on this machine that listens on this Unix socket.
    pub fn at_socket(path: impl Into<PathBuf>) -> Self {
        Self {
            url: Url::parse("ws://localhost/ws").expect("a good address"),
            way: Way::Socket(path.into()),
        }
    }

    /// A daemon that waits at a relay. `relay` is the host and port, and `place` is what the daemon
    /// is called there.
    pub fn at_relay(
        relay: &str,
        is_secure: bool,
        place: &str,
        daemon: PublicKey,
    ) -> Result<Self, NotAnAddress> {
        let scheme = if is_secure { "wss" } else { "ws" };
        let mut address: Self = format!("{scheme}://{relay}/ws").parse()?;
        if address.url.path() != "/ws" || address.url.query().is_some() {
            return Err(NotAnAddress(relay.into()));
        }
        address.url.query_pairs_mut().extend_pairs([
            ("serverId", place),
            ("role", "client"),
            ("v", "2"),
        ]);
        address.way = Way::Relay(daemon);
        Ok(address)
    }

    pub fn as_str(&self) -> &str {
        self.url.as_str()
    }

    /// The Unix socket to connect to. The text of the address is only for the greeting then.
    pub fn socket(&self) -> Option<&Path> {
        match &self.way {
            Way::Socket(path) => Some(path),
            Way::Network | Way::Relay(_) => None,
        }
    }

    /// The key of the daemon, if there is a relay between.
    pub fn relayed_to(&self) -> Option<&PublicKey> {
        match &self.way {
            Way::Relay(daemon) => Some(daemon),
            Way::Network | Way::Socket(_) => None,
        }
    }

    /// The name or number of the machine, as a URL has it, if it is reached directly over the
    /// network.
    pub fn direct_host(&self) -> Option<&str> {
        self.url.host_str().filter(|_| self.way == Way::Network)
    }

    /// Whether what is sent there never leaves this machine.
    pub fn is_local(&self) -> bool {
        match self.url.host() {
            Some(Host::Domain(name)) => {
                let name = name.to_lowercase();
                name == "localhost"
                    || name.ends_with(".localhost")
                    // The standard only reads numbers as an address in some kinds of URL.
                    || name.parse().is_ok_and(|ip: Ipv4Addr| ip.is_loopback())
            }
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_machine_is_local() {
        for (address, local) in [
            ("ws://localhost:6767/ws", true),
            ("ws://paseo.LOCALHOST/ws", true),
            ("ws://127.0.0.1:6767/ws", true),
            ("ws://127.9.9.9/ws", true),
            ("ws://[::1]:6767/ws", true),
            ("ws://192.168.1.2:6767/ws", false),
            ("wss://localhost.example.com/ws", false),
        ] {
            let parsed: Address = address.parse().unwrap();
            assert_eq!(parsed.is_local(), local, "{address}");
        }
    }

    #[test]
    fn a_socket_is_local() {
        let address = Address::at_socket("/a/owner.sock");
        assert!(address.is_local());
        assert_eq!(address.socket(), Some(Path::new("/a/owner.sock")));
    }

    #[test]
    fn a_relay_is_told_where_the_daemon_waits() {
        let key = PublicKey::read(&format!("{}=", "A".repeat(43))).unwrap();
        let at = |relay: &str| Address::at_relay(relay, true, "srv a&b", key);
        let address = at("relay.example:8443").unwrap();
        assert_eq!(
            address.as_str(),
            "wss://relay.example:8443/ws?serverId=srv+a%26b&role=client&v=2"
        );
        assert_eq!(address.relayed_to(), Some(&key));
        for wrong in ["", "relay.example/x", "relay.example?x", "relay.example#x"] {
            assert!(at(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn its_host_fits_into_another_url() {
        for (address, host) in [
            ("ws://dev.example.com:6767/ws", "dev.example.com"),
            ("ws://192.168.1.2/ws", "192.168.1.2"),
            ("ws://[fd00::2]:6767/ws", "[fd00::2]"),
        ] {
            let address: Address = address.parse().unwrap();
            assert_eq!(address.direct_host(), Some(host));
        }
        let key = PublicKey::read(&format!("{}=", "A".repeat(43))).unwrap();
        let relayed = Address::at_relay("relay.example", true, "srv", key).unwrap();
        for elsewhere in [relayed, Address::at_socket("/a/owner.sock")] {
            assert_eq!(elsewhere.direct_host(), None);
        }
    }

    #[test]
    fn other_addresses_are_refused() {
        for address in ["", "localhost:6767", "http://localhost:6767", "ws://"] {
            assert!(address.parse::<Address>().is_err(), "{address}");
        }
    }
}
