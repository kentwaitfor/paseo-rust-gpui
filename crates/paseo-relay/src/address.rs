//! `relay://` addresses. They say the same as a pairing link and can also have the daemon's password.

use std::fmt;

use url::Url;

use crate::offer::{Offer, PROTECTED, Relay, RouteId};

/// Before an address in a link to the web app.
const MARK: &str = "#connect=";

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("Invalid relay connection URI")]
    Invalid,
    #[error("Relay connection URI requires a server id and key")]
    Incomplete,
    #[error("Relay connection URI has an unsupported security mode")]
    Security,
    #[error("Relay connection URI has duplicate route parameters")]
    TwoRoutes,
    #[error("Relay connection URI has an invalid route")]
    Route,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    pub offer: Offer,
    pub password: Option<String>,
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Address")
            .field("offer", &self.offer)
            .finish_non_exhaustive()
    }
}

impl Address {
    pub fn read(text: &str) -> Result<Self, AddressError> {
        let text = text.trim();
        let invalid = AddressError::Invalid;
        let url = match text.split_once(MARK) {
            Some((_, address)) => Url::parse(&decoded(address).ok_or(invalid)?),
            None => Url::parse(text),
        };
        let url = url.map_err(|_| invalid)?;
        let (Some(host), Some(port)) = (url.host_str().filter(|host| !host.is_empty()), url.port())
        else {
            return Err(invalid);
        };
        let has_user = !url.username().is_empty() || !url.password().unwrap_or_default().is_empty();
        if url.scheme() != "relay" || has_user || port == 0 {
            return Err(invalid);
        }
        let values = |name: &str| {
            let found = url.query_pairs().filter(|(key, _)| key == name);
            found
                .map(|(_, value)| value.into_owned())
                .collect::<Vec<_>>()
        };
        let value = |name| values(name).into_iter().next();
        let server_id = url.path().strip_prefix('/').unwrap_or_default();
        let server_id = decoded(server_id).ok_or(invalid)?;
        let public_key = value("key").unwrap_or_default();
        if server_id.is_empty() || public_key.is_empty() || server_id.contains('/') {
            return Err(AddressError::Incomplete);
        }
        let protected = match value("security").as_deref() {
            None => false,
            Some(PROTECTED) => true,
            Some(_) => return Err(AddressError::Security),
        };
        let route = match &values("route")[..] {
            [] => None,
            [route] => Some(RouteId::new(route).ok_or(AddressError::Route)?),
            _ => return Err(AddressError::TwoRoutes),
        };
        Ok(Self {
            offer: Offer {
                server_id,
                public_key,
                relay: Relay {
                    endpoint: format!("{host}:{port}"),
                    use_tls: Some(value("ssl").as_deref() == Some("true")),
                    route,
                },
                protected,
            },
            password: value("password").filter(|password| !password.is_empty()),
        })
    }

    /// `None` if the relay's host and port do not make an address.
    pub fn write(&self) -> Option<String> {
        let Offer {
            server_id,
            public_key,
            relay,
            protected,
        } = &self.offer;
        let id = encoded(server_id);
        let mut url = Url::parse(&format!("relay://{}/{id}", relay.endpoint)).ok()?;
        // Offers with a route never left it open whether the relay uses TLS, except by mistake.
        let guess = || relay.route.is_some() && relay.endpoint.trim().ends_with(":443");
        let more = [
            relay.route.as_ref().map(|route| ("route", route.as_str())),
            relay
                .use_tls
                .unwrap_or_else(guess)
                .then_some(("ssl", "true")),
            protected.then_some(("security", PROTECTED)),
            self.password
                .as_deref()
                .map(|password| ("password", password)),
        ];
        url.query_pairs_mut()
            .append_pair("key", public_key)
            .extend_pairs(more.into_iter().flatten());
        Some(url.into())
    }
}

/// The opposite of [`encoded`]. `None` if a `%` has no two digits after it.
fn decoded(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut decoded = vec![];
    while let Some(byte) = bytes.next() {
        decoded.push(match byte {
            b'%' => {
                let mut digit = || char::from(bytes.next()?).to_digit(16);
                u8::try_from(digit()? * 16 + digit()?).ok()?
            }
            byte => byte,
        });
    }
    String::from_utf8(decoded).ok()
}

/// As JavaScript's `encodeURIComponent`.
fn encoded(text: &str) -> String {
    let encode = |byte: u8| match byte {
        b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => char::from(byte).into(),
        byte if byte.is_ascii_alphanumeric() => char::from(byte).into(),
        byte => format!("%{byte:02X}"),
    };
    text.bytes().map(encode).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTE: &str = "rt-2nrmx77olntinarpfhkhs7win5pheswrd3tjcup6foc3uqkiz4dq";

    fn address(endpoint: &str) -> Address {
        Address {
            offer: Offer {
                server_id: "srv_a b/ü'".into(),
                public_key: "a+b/c=".into(),
                relay: Relay {
                    endpoint: endpoint.into(),
                    use_tls: None,
                    route: None,
                },
                protected: false,
            },
            password: None,
        }
    }

    /// The addresses are what Paseo's own function made.
    #[test]
    fn an_address_has_the_same_letters_as_paseos() {
        let mut one = address("relay.example.com:443");
        one.offer.relay.use_tls = Some(true);
        one.offer.protected = true;
        let start = "relay://relay.example.com:443/srv_a%20b%2F%C3%BC'?key=a%2Bb%2Fc%3D";
        let expected = format!("{start}&ssl=true&security=protected");
        assert_eq!(one.write(), Some(expected));

        let mut one = address("[::1]:80");
        one.password = Some("p w&*~'ü".into());
        let start = "relay://[::1]:80/srv_a%20b%2F%C3%BC'?key=a%2Bb%2Fc%3D";
        let expected = format!("{start}&password=p+w%26*%7E%27%C3%BC");
        assert_eq!(one.write(), Some(expected));

        let mut one = address("r.example:443");
        one.offer.relay.route = RouteId::new(ROUTE);
        let start = "relay://r.example:443/srv_a%20b%2F%C3%BC'?key=a%2Bb%2Fc%3D";
        let expected = format!("{start}&route={ROUTE}");
        assert_eq!(one.write(), Some(format!("{expected}&ssl=true")));
        one.offer.relay.use_tls = Some(false);
        assert_eq!(one.write(), Some(expected));
    }

    #[test]
    fn an_address_can_be_in_a_link() {
        let link = "https://a/#connect=relay%3A%2F%2FH.a%3A1%2Fs%3Fkey%3Dk%26password%3Dx";
        let found = Address::read(link).unwrap();
        assert_eq!(
            found,
            Address::read("relay://H.a:1/s?key=k&password=x").unwrap()
        );
        assert_eq!(found.password.as_deref(), Some("x"));
        assert_eq!(found.offer.relay.endpoint, "H.a:1");
        assert_eq!(found.offer.relay.use_tls, Some(false));
        let shown = format!("{found:?}");
        assert!(!shown.contains('x') && !shown.contains('k'), "{shown}");
    }

    #[test]
    fn a_wrong_address_is_refused() {
        let twice = format!("relay://h:1/s?key=k&route={ROUTE}&route={ROUTE}");
        let cases = [
            ("relay://h/s?key=k", AddressError::Invalid),
            ("relay://h:0/s?key=k", AddressError::Invalid),
            ("relay://u@h:1/s?key=k", AddressError::Invalid),
            ("relay://h:1/%zz?key=k", AddressError::Invalid),
            ("tcp://h:1/s?key=k", AddressError::Invalid),
            ("relay://h:1/s", AddressError::Incomplete),
            ("relay://h:1/?key=k", AddressError::Incomplete),
            ("relay://h:1/a%2Fb?key=k", AddressError::Incomplete),
            ("relay://h:1/s?key=k&security=x", AddressError::Security),
            ("relay://h:1/s?key=k&route=", AddressError::Route),
            (&twice, AddressError::TwoRoutes),
        ];
        for (address, error) in cases {
            assert_eq!(Address::read(address), Err(error), "{address}");
        }
        assert!(Address::read("relay://[::1]:5/s?key=k").is_ok());
    }
}
