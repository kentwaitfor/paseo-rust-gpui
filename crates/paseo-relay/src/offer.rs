//! A pairing link: everything that a client needs to reach one daemon through the relay. Whoever has
//! it can use the daemon, so it must never get into a log.

use std::fmt;

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use serde::Serialize;
use serde_json::Value;

const MARK: &str = "#offer=";
/// The only security that an offer can ask for.
pub(crate) const PROTECTED: &str = "protected";
/// As forgiving as browsers.
const FORGIVING: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

/// Reads either kind of base64.
pub(crate) fn forgiving(text: &str) -> Option<Vec<u8>> {
    let standard = |letter| match letter {
        '-' => '+',
        '_' => '/',
        letter => letter,
    };
    let text = text.chars().filter(|letter| !letter.is_ascii_whitespace());
    let text: String = text.map(standard).collect();
    FORGIVING.decode(text).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OfferError {
    #[error("Invalid connection offer payload")]
    Payload,
    #[error("Unsupported connection offer version")]
    Version,
    #[error("Invalid connection offer serverId")]
    ServerId,
    #[error("Invalid connection offer daemonPublicKeyB64")]
    PublicKey,
    #[error("Invalid connection offer minimumSecurityMode")]
    Security,
    #[error("Invalid connection offer relay")]
    Relay,
    #[error("Invalid connection offer relay endpoint")]
    Endpoint,
    #[error("Invalid connection offer relay useTls")]
    Tls,
    #[error("Invalid connection offer relay routeId")]
    Route,
}

/// A place on the relay that a daemon can give up for another one, unlike its lasting id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RouteId(String);

impl RouteId {
    pub fn new(text: &str) -> Option<Self> {
        let rest = text.strip_prefix("rt-")?;
        let is_right = |byte: u8| matches!(byte, b'a'..=b'z' | b'2'..=b'7');
        (rest.len() == 52 && rest.bytes().all(is_right)).then(|| Self(text.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Relay {
    /// Host and port.
    pub endpoint: String,
    /// `None` in older offers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_tls: Option<bool>,
    /// Without one the daemon waits at its lasting id.
    #[serde(rename = "routeId", skip_serializing_if = "Option::is_none")]
    pub route: Option<RouteId>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Offer {
    pub server_id: String,
    /// In base64. A client believes only a daemon that has the other half of this key.
    pub public_key: String,
    pub relay: Relay,
    /// The daemon refuses the older encryption.
    pub protected: bool,
}

/// Without the server's id and key.
impl fmt::Debug for Offer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Offer")
            .field("endpoint", &self.relay.endpoint)
            .field("protected", &self.protected)
            .finish_non_exhaustive()
    }
}

/// The order of the fields is Paseo's, because the link is made of the text.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Written<'a> {
    v: u8,
    server_id: &'a str,
    #[serde(rename = "daemonPublicKeyB64")]
    public_key: &'a str,
    relay: &'a Relay,
    #[serde(skip_serializing_if = "Option::is_none")]
    minimum_security_mode: Option<&'static str>,
}

impl Offer {
    /// The link that opens the web app or the app on a phone with this offer.
    pub fn link(&self, app: &str) -> String {
        let written = Written {
            v: if self.relay.route.is_some() { 3 } else { 2 },
            server_id: &self.server_id,
            public_key: &self.public_key,
            relay: &self.relay,
            minimum_security_mode: self.protected.then_some(PROTECTED),
        };
        let app = app.strip_suffix('/').unwrap_or(app);
        // Texts and switches always fit into JSON.
        let written = serde_json::to_string(&written).unwrap_or_default();
        format!("{app}/{MARK}{}", URL_SAFE_NO_PAD.encode(written))
    }

    /// Reads a link. `None` if the text has no offer in it.
    pub fn from_link(link: &str) -> Result<Option<Self>, OfferError> {
        let Some((_, offer)) = link.split_once(MARK) else {
            return Ok(None);
        };
        let offer = offer.trim();
        if offer.is_empty() {
            return Ok(None);
        }
        let offer = forgiving(offer).ok_or(OfferError::Payload)?;
        let offer = serde_json::from_slice(&offer).map_err(|_| OfferError::Payload)?;
        Self::read(&offer).map(Some)
    }

    fn read(offer: &Value) -> Result<Self, OfferError> {
        if !offer.is_object() {
            return Err(OfferError::Payload);
        }
        let has_route = match offer["v"].as_f64() {
            Some(2.0) => false,
            Some(3.0) => true,
            _ => return Err(OfferError::Version),
        };
        let server_id = text(&offer["serverId"]).ok_or(OfferError::ServerId)?;
        let public_key = text(&offer["daemonPublicKeyB64"]).ok_or(OfferError::PublicKey)?;
        let protected = match offer.get("minimumSecurityMode") {
            None => false,
            Some(mode) if mode == PROTECTED => true,
            Some(_) => return Err(OfferError::Security),
        };
        let relay = offer["relay"].as_object().ok_or(OfferError::Relay)?;
        let endpoint = relay.get("endpoint").and_then(text);
        let endpoint = endpoint.ok_or(OfferError::Endpoint)?;
        let use_tls = match relay.get("useTls") {
            None => None,
            Some(Value::Bool(on)) => Some(*on),
            Some(_) => return Err(OfferError::Tls),
        };
        let route = || RouteId::new(relay.get("routeId")?.as_str()?);
        let route = match has_route {
            true => Some(route().ok_or(OfferError::Route)?),
            false => None,
        };
        Ok(Self {
            server_id,
            public_key,
            relay: Relay {
                endpoint,
                use_tls,
                route,
            },
            protected,
        })
    }
}

fn text(value: &Value) -> Option<String> {
    let text = value.as_str().filter(|text| !text.is_empty());
    text.map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ROUTE: &str = "rt-2nrmx77olntinarpfhkhs7win5pheswrd3tjcup6foc3uqkiz4dq";

    fn offer() -> Offer {
        Offer {
            server_id: "srv_legacy".into(),
            public_key: "pubkey".into(),
            relay: Relay {
                endpoint: "relay.paseo.sh:443".into(),
                use_tls: Some(true),
                route: None,
            },
            protected: true,
        }
    }

    fn link(offer: &Value) -> String {
        format!(
            "https://app.paseo.sh/#offer={}",
            URL_SAFE_NO_PAD.encode(offer.to_string())
        )
    }

    fn read(offer: &Value) -> Result<Offer, OfferError> {
        Offer::from_link(&link(offer)).map(Option::unwrap)
    }

    #[test]
    fn a_link_has_the_same_letters_as_paseos() {
        let text = concat!(
            r#"{"v":2,"serverId":"srv_legacy","daemonPublicKeyB64":"pubkey","#,
            r#""relay":{"endpoint":"relay.paseo.sh:443","useTls":true},"#,
            r#""minimumSecurityMode":"protected"}"#
        );
        let expected = format!("https://a.example/#offer={}", URL_SAFE_NO_PAD.encode(text));
        assert_eq!(offer().link("https://a.example/"), expected);
        assert_eq!(offer().link("https://a.example"), expected);
        assert_eq!(Offer::from_link(&expected), Ok(Some(offer())));
    }

    #[test]
    fn a_route_makes_it_the_third_version() {
        let mut offer = offer();
        offer.relay.route = RouteId::new(ROUTE);
        let written = offer.link("https://a.example");
        assert_eq!(Offer::from_link(&written), Ok(Some(offer)));
        let short = format!("rt-{}", "a".repeat(51));
        let large = format!("rt-{}", "A".repeat(52));
        for wrong in ["", "srv_not_a_route", "rt-bad", &short, &large] {
            let relay = json!({ "endpoint": "a:1", "routeId": wrong });
            let wrong =
                json!({ "v": 3, "serverId": "s", "daemonPublicKeyB64": "k", "relay": relay });
            assert_eq!(read(&wrong), Err(OfferError::Route));
        }
    }

    #[test]
    fn older_and_newer_offers_can_be_read() {
        let found = read(&json!({
            "v": 2,
            "serverId": "server-123",
            "daemonPublicKeyB64": "pubkey",
            "relay": { "endpoint": "relay.example.com:80", "extra": "future" },
        }));
        let found = found.unwrap();
        assert_eq!(found.relay.use_tls, None);
        assert!(!found.protected);
    }

    #[test]
    fn a_link_can_have_spaces_and_padding() {
        let written = offer().link("");
        let padding = "=".repeat((4 - (written.len() - "/#offer=".len()) % 4) % 4);
        for one in [format!("  {written}\n"), format!("{written}{padding}")] {
            assert_eq!(Offer::from_link(&one), Ok(Some(offer())));
        }
        for none in ["https://app.paseo.sh/pair", "https://app.paseo.sh/#offer= "] {
            assert_eq!(Offer::from_link(none), Ok(None));
        }
        assert_eq!(Offer::from_link("#offer=%"), Err(OfferError::Payload));
    }

    #[test]
    fn a_wrong_offer_is_refused() {
        let right = json!({
            "v": 2, "serverId": "s", "daemonPublicKeyB64": "k", "relay": { "endpoint": "a:1" },
        });
        assert!(read(&right).is_ok());
        let cases = [
            ("/v", json!(4), OfferError::Version),
            ("/serverId", json!(""), OfferError::ServerId),
            ("/daemonPublicKeyB64", json!(1), OfferError::PublicKey),
            ("/relay", json!([]), OfferError::Relay),
            ("/relay/endpoint", json!(""), OfferError::Endpoint),
        ];
        for (at, wrong, error) in cases {
            let mut offer = right.clone();
            *offer.pointer_mut(at).unwrap() = wrong;
            assert_eq!(read(&offer), Err(error));
        }
        let mut offer = right.clone();
        offer["minimumSecurityMode"] = "none".into();
        assert_eq!(read(&offer), Err(OfferError::Security));
        let mut offer = right;
        offer["relay"]["useTls"] = "yes".into();
        assert_eq!(read(&offer), Err(OfferError::Tls));
        assert_eq!(read(&json!([])), Err(OfferError::Payload));
    }

    #[test]
    fn a_log_shows_neither_the_key_nor_the_id() {
        let shown = format!("{:?}", offer());
        assert!(!shown.contains("pubkey") && !shown.contains("srv_"));
    }
}
