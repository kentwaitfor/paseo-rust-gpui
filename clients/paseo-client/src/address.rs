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
    fn other_addresses_are_refused() {
        for address in ["", "localhost:6767", "http://localhost:6767", "ws://"] {
            assert!(address.parse::<Address>().is_err(), "{address}");
        }
    }
}
