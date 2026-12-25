//! Where a daemon listens.

use std::net::Ipv4Addr;

use url::{Host, Url};

/// The address of a daemon's WebSocket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address(Url);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Not the address of a WebSocket: {0}")]
pub struct NotAnAddress(String);

impl std::str::FromStr for Address {
    type Err = NotAnAddress;

    fn from_str(text: &str) -> Result<Self, NotAnAddress> {
        let url = Url::parse(text).map_err(|_| NotAnAddress(text.into()))?;
        let fits = matches!(url.scheme(), "ws" | "wss") && url.has_host();
        fits.then_some(Self(url))
            .ok_or_else(|| NotAnAddress(text.into()))
    }
}

impl Address {
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// The name or number of the machine, as a URL has it.
    pub fn host(&self) -> &str {
        // Without one it would not be an address.
        self.0.host_str().unwrap_or_default()
    }

    /// Where the same daemon hands out the file that a token stands for.
    #[must_use]
    pub fn download(&self, token: &str) -> String {
        let scheme = if self.is_secure() { "https" } else { "http" };
        let mut url = Url::parse(&format!("{scheme}://{}", self.authority()))
            .expect("a host and a port that were in an address");
        url.set_path("/api/files/download");
        url.query_pairs_mut().append_pair("token", token);
        url.into()
    }

    fn is_secure(&self) -> bool {
        self.0.scheme() == "wss"
    }

    /// The host and the port, without a name or a password.
    fn authority(&self) -> &str {
        let authority = self.0.authority();
        authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host)
    }

    /// Whether what is sent there never leaves this machine.
    pub fn is_local(&self) -> bool {
        match self.0.host() {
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
    fn its_host_fits_into_another_url() {
        for (address, host) in [
            ("ws://dev.example.com:6767/ws", "dev.example.com"),
            ("ws://192.168.1.2/ws", "192.168.1.2"),
            ("ws://[fd00::2]:6767/ws", "[fd00::2]"),
        ] {
            assert_eq!(address.parse::<Address>().unwrap().host(), host);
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
            assert_eq!(parsed.download("a&b"), download);
        }
    }

    #[test]
    fn other_addresses_are_refused() {
        for address in ["", "localhost:6767", "http://localhost:6767", "ws://"] {
            assert!(address.parse::<Address>().is_err(), "{address}");
        }
    }
}
