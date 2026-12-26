//! Where a daemon listens.

use std::net::Ipv4Addr;
use std::num::NonZeroU16;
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
    /// Through a program that leads to the machine of the daemon.
    Ssh(Ssh),
}

/// What the user's own `ssh` is told, to reach a daemon that listens only on its own machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ssh {
    machine: String,
    port: Option<NonZeroU16>,
    daemon: NonZeroU16,
}

impl Ssh {
    /// `machine` is a word that `ssh` knows, such as `me@box`. What it would take for an option is
    /// refused.
    pub fn new(
        machine: &str,
        port: Option<NonZeroU16>,
        daemon: NonZeroU16,
    ) -> Result<Self, NotAnAddress> {
        let is_word = !machine.is_empty() && !machine.contains(char::is_whitespace);
        if !is_word || machine.starts_with('-') {
            return Err(NotAnAddress(machine.into()));
        }
        Ok(Self {
            machine: machine.into(),
            port,
            daemon,
        })
    }

    pub fn machine(&self) -> &str {
        &self.machine
    }

    /// It never asks the user anything, and passes bytes on between itself and the daemon.
    pub fn arguments(&self) -> Vec<String> {
        let mut arguments = vec!["-T".to_owned()];
        for option in [
            "BatchMode=yes",
            "ConnectTimeout=10",
            "ClearAllForwardings=yes",
            "ExitOnForwardFailure=yes",
        ] {
            arguments.extend(["-o".into(), option.into()]);
        }
        if let Some(port) = self.port {
            arguments.extend(["-p".into(), port.to_string()]);
        }
        let daemon = format!("127.0.0.1:{}", self.daemon);
        arguments.extend(["-W".into(), daemon, self.machine.clone()]);
        arguments
    }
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

    /// A daemon on another machine, where SSH leads.
    pub fn through_ssh(ssh: Ssh) -> Self {
        let url = format!("ws://127.0.0.1:{}/ws", ssh.daemon);
        Self {
            url: Url::parse(&url).expect("a good address"),
            way: Way::Ssh(ssh),
        }
    }

    pub fn as_str(&self) -> &str {
        self.url.as_str()
    }

    /// The Unix socket to connect to. The text of the address is only for the greeting then.
    pub fn socket(&self) -> Option<&Path> {
        match &self.way {
            Way::Socket(path) => Some(path),
            Way::Network | Way::Relay(_) | Way::Ssh(_) => None,
        }
    }

    /// The key of the daemon, if there is a relay between.
    pub fn relayed_to(&self) -> Option<&PublicKey> {
        match &self.way {
            Way::Relay(daemon) => Some(daemon),
            Way::Network | Way::Socket(_) | Way::Ssh(_) => None,
        }
    }

    /// How SSH leads to the daemon. The text of the address says where it is on the other machine then.
    pub fn ssh(&self) -> Option<&Ssh> {
        match &self.way {
            Way::Ssh(ssh) => Some(ssh),
            Way::Network | Way::Socket(_) | Way::Relay(_) => None,
        }
    }

    /// The name or number of the machine, as a URL has it, if it is reached directly over the
    /// network.
    pub fn direct_host(&self) -> Option<&str> {
        self.url.host_str().filter(|_| self.way == Way::Network)
    }

    /// Where the same daemon hands out the file that a token stands for. Only one that is reached
    /// directly over the network does that.
    #[must_use]
    pub fn download(&self, token: &str) -> Option<String> {
        if self.way != Way::Network {
            return None;
        }
        let scheme = if self.is_secure() { "https" } else { "http" };
        let mut url = Url::parse(&format!("{scheme}://{}", self.authority()))
            .expect("a host and a port that were in an address");
        url.set_path("/api/files/download");
        url.query_pairs_mut().append_pair("token", token);
        Some(url.into())
    }

    fn is_secure(&self) -> bool {
        self.url.scheme() == "wss"
    }

    /// The host and the port, without a name or a password.
    fn authority(&self) -> &str {
        let authority = self.url.authority();
        authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host)
    }

    /// Whether what is sent there never leaves this machine.
    pub fn is_local(&self) -> bool {
        if self.ssh().is_some() {
            return false;
        }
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

    // The case is Paseo's own.
    #[test]
    fn ssh_asks_nothing_and_leads_to_the_daemon() {
        let port = |port| NonZeroU16::new(port).unwrap();
        let ssh = Ssh::new("deploy@build-box", Some(port(2222)), port(7777)).unwrap();
        assert_eq!(
            ssh.arguments().join(" "),
            "-T -o BatchMode=yes -o ConnectTimeout=10 -o ClearAllForwardings=yes \
             -o ExitOnForwardFailure=yes -p 2222 -W 127.0.0.1:7777 deploy@build-box"
        );
        let address = Address::through_ssh(ssh);
        assert_eq!(address.as_str(), "ws://127.0.0.1:7777/ws");
        assert!(!address.is_local());
        for wrong in ["", "-oProxyCommand=bad", "bad host"] {
            assert!(Ssh::new(wrong, None, port(1)).is_err(), "{wrong}");
        }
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
    }

    #[test]
    fn a_daemon_hands_out_files_where_it_listens() {
        for (address, download) in [
            (
                "ws://localhost:6869/ws",
                "http://localhost:6869/api/files/download?token=a%26b",
            ),
            (
                "wss://me:secret@example.com/paseo/ws?x=1",
                "https://example.com/api/files/download?token=a%26b",
            ),
            (
                "ws://[::1]:6869/ws",
                "http://[::1]:6869/api/files/download?token=a%26b",
            ),
        ] {
            let parsed: Address = address.parse().unwrap();
            assert_eq!(parsed.download("a&b").as_deref(), Some(download));
        }
        let key = PublicKey::read(&format!("{}=", "A".repeat(43))).unwrap();
        let relayed = Address::at_relay("relay.example", true, "srv", key).unwrap();
        let ssh = Address::through_ssh(Ssh::new("box", None, NonZeroU16::MIN).unwrap());
        for elsewhere in [relayed, ssh, Address::at_socket("/a/owner.sock")] {
            assert_eq!(elsewhere.download("a"), None);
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
