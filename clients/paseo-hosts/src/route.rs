//! What to call the way to a daemon, in Paseo's words.

use std::net::Ipv4Addr;

use crate::{Direct, Endpoint};

/// The kind of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// To the daemon on this machine, over its loopback address.
    Loopback,
    Tailscale,
    Direct,
}

impl Route {
    /// `is_local` tells that the daemon runs on this machine.
    pub fn of(connection: &Direct, is_local: bool) -> Self {
        let endpoint = &connection.endpoint;
        if is_local && is_loopback(endpoint) {
            Self::Loopback
        } else if is_tailscale(endpoint) {
            Self::Tailscale
        } else {
            Self::Direct
        }
    }

    /// Where the ways of one host are listed.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Loopback => "Localhost",
            Self::Tailscale => "Tailscale",
            Self::Direct => "Direct",
        }
    }

    /// One line for a list of hosts. A local one says no address there.
    pub fn in_short(self, connection: &Direct) -> String {
        match self {
            Self::Loopback => "Local".into(),
            Self::Tailscale | Self::Direct => {
                format!("{} · {}", self.title(), address(&connection.endpoint))
            }
        }
    }
}

/// The address without a port that every web server has.
pub fn address(endpoint: &Endpoint) -> String {
    let text = endpoint.to_string();
    let short = text.strip_suffix(":443").or(text.strip_suffix(":80"));
    short.map(str::to_owned).unwrap_or(text)
}

fn is_loopback(endpoint: &Endpoint) -> bool {
    let host = endpoint.host().to_lowercase();
    ["localhost", "127.0.0.1", "::1"].contains(&host.as_str())
}

fn is_tailscale(endpoint: &Endpoint) -> bool {
    let host = endpoint.host().to_lowercase();
    let is_named = host
        .strip_suffix(".ts.net")
        .is_some_and(|it| !it.is_empty());
    // Tailscale's part of the addresses for carriers, 100.64.0.0/10.
    let is_v4 = host.parse::<Ipv4Addr>().is_ok_and(|host| {
        let [first, second, ..] = host.octets();
        first == 100 && (64..=127).contains(&second)
    });
    is_named || is_v4 || host.starts_with("fd7a:115c:a1e0:")
}

/// How long an answer took.
pub fn latency(milliseconds: f64) -> String {
    if milliseconds < 1. {
        return format!("{}µs", (milliseconds * 1000. + 0.5).floor());
    }
    if milliseconds < 1000. {
        return format!("{}ms", (milliseconds + 0.5).floor());
    }
    let tenths = (milliseconds / 100. + 0.5).floor();
    format!("{}s", tenths / 10.)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Direct {
        Direct {
            endpoint: Endpoint::read(text).unwrap(),
            use_tls: false,
        }
    }

    // The cases are Paseo's own.
    #[test]
    fn tailscale_is_told_by_its_names_and_addresses() {
        for there in [
            "mac-mini.tail123.ts.net:6767",
            "Mac-Mini.Tail123.TS.NET:443",
            "100.64.0.1:6767",
            "100.100.42.9:6767",
            "100.127.255.254:6767",
            "[fd7a:115c:a1e0::1]:6767",
        ] {
            assert_eq!(Route::of(&at(there), true), Route::Tailscale, "{there}");
        }
        for other in [
            ".ts.net:1",
            "100.63.255.255:6767",
            "100.128.0.1:6767",
            "192.168.1.25:6767",
            "not-ts.net.example.com:6767",
        ] {
            assert_eq!(Route::of(&at(other), true), Route::Direct, "{other}");
        }
    }

    #[test]
    fn a_loopback_address_is_local_only_on_this_machine() {
        let place = at("localhost:6767");
        assert_eq!(Route::of(&place, true).in_short(&place), "Local");
        let other = Route::of(&place, false);
        assert_eq!(other.in_short(&place), "Direct · localhost:6767");
    }

    #[test]
    fn usual_ports_are_left_out() {
        let short = |text: &str| address(&at(text).endpoint);
        assert_eq!(short("devbox.example.com:443"), "devbox.example.com");
        assert_eq!(short("example.com:80"), "example.com");
        assert_eq!(short("127.0.0.1:6767"), "127.0.0.1:6767");
    }

    #[test]
    fn a_latency_has_the_unit_that_fits() {
        let all = [0.25, 12.5, 999.4, 1000., 1250., 2040.].map(latency);
        assert_eq!(all, ["250µs", "13ms", "999ms", "1s", "1.3s", "2s"]);
    }
}
