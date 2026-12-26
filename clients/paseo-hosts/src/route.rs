//! What to call the way to a daemon, in Paseo's words.

use std::net::Ipv4Addr;

use crate::{Connection, Endpoint};

/// The kind of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// To the daemon on this machine, over its loopback address.
    Loopback,
    Tailscale,
    Direct,
    Relay,
    Ssh,
    /// To the daemon on this machine, past every network.
    Socket,
}

impl Route {
    /// `is_local` tells that the daemon runs on this machine.
    pub fn of(connection: &Connection, is_local: bool) -> Self {
        let endpoint = match connection {
            Connection::Tcp(direct) => &direct.endpoint,
            Connection::Socket(_) => return Self::Socket,
            Connection::Relay(_) => return Self::Relay,
            Connection::Ssh(_) => return Self::Ssh,
        };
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
            Self::Relay => "Relay",
            Self::Ssh => "SSH",
            Self::Socket => "Local socket",
        }
    }

    /// One line for a list of hosts. A local one says no address there.
    pub fn in_short(self, connection: &Connection) -> String {
        match self {
            Self::Loopback | Self::Socket => "Local".into(),
            Self::Tailscale | Self::Direct | Self::Relay | Self::Ssh => {
                format!("{} · {}", self.title(), place(connection))
            }
        }
    }
}

/// Where a connection leads, as a list of them says it.
pub fn place(connection: &Connection) -> String {
    match connection {
        Connection::Tcp(direct) => address(&direct.endpoint),
        Connection::Relay(relayed) => address(&relayed.endpoint),
        Connection::Ssh(way) => way.host.as_str().to_owned(),
        // The folders before the last one are the same for every socket of a person.
        Connection::Socket(path) => {
            let path = path.as_str();
            let parts: Vec<_> = path
                .split(['\\', '/'])
                .filter(|it| !it.is_empty())
                .collect();
            match parts.as_slice() {
                [_, .., folder, name] => format!("…/{folder}/{name}"),
                _ => path.to_owned(),
            }
        }
    }
}

/// The address without a port that every web server has.
fn address(endpoint: &Endpoint) -> String {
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
    use crate::Direct;

    fn at(text: &str) -> Connection {
        Connection::from_listen(text).unwrap()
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
    fn a_socket_shows_its_end() {
        let socket = at("/var/folders/ab/T/paseo-501/owner-a1b2.sock");
        let route = Route::of(&socket, false);
        assert_eq!(
            (route.title(), route.in_short(&socket)),
            ("Local socket", "Local".into())
        );
        assert_eq!(place(&socket), "…/paseo-501/owner-a1b2.sock");
        assert_eq!(place(&at("/run/x.sock")), "/run/x.sock");
    }

    #[test]
    fn ssh_shows_only_the_machine() {
        let way: crate::RemoteSsh = "ssh://me@box:22?daemonPort=1".parse().unwrap();
        let way = Connection::Ssh(way);
        assert_eq!(Route::of(&way, true).in_short(&way), "SSH · me@box");
    }

    #[test]
    fn usual_ports_are_left_out() {
        let short = |text: &str| {
            place(&Connection::Tcp(Direct {
                endpoint: Endpoint::read(text).unwrap(),
                use_tls: false,
            }))
        };
        assert_eq!(short("devbox.example.com:443"), "devbox.example.com");
        assert_eq!(short("example.com:80"), "example.com");
        assert_eq!(short("127.0.0.1:6767"), "127.0.0.1:6767");
        assert_eq!(short("[::1]:80"), "[::1]");
    }

    #[test]
    fn a_latency_has_the_unit_that_fits() {
        let all = [0.25, 12.5, 999.4, 1000., 1250., 2040.].map(latency);
        assert_eq!(all, ["250µs", "13ms", "999ms", "1s", "1.3s", "2s"]);
    }
}
