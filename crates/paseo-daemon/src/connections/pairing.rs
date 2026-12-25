//! The link and the QR code with which another device finds this daemon through the relay. Both are
//! as good as a password, so they never get into the log.

mod qr;

use paseo_protocol::{
    DaemonGetPairingOfferRequest, DaemonGetPairingOfferResponse,
    DaemonGetPairingOfferResponsePayload, SessionOutboundMessage,
};
use paseo_relay::{Offer, Relay};

use super::{Daemon, settings};
use crate::adapters::identity::PublicKey;
use crate::config::RelayPlace;

/// What a link says about this daemon, besides its id.
pub struct Pairing {
    pub public_key: PublicKey,
    pub relay: RelayPlace,
}

impl Pairing {
    fn link(&self, server_id: &str, app: &str, protected: bool) -> String {
        let offer = Offer {
            server_id: server_id.into(),
            public_key: self.public_key.0.clone(),
            relay: Relay {
                endpoint: self.relay.endpoint.clone(),
                use_tls: Some(self.relay.use_tls),
                route: None,
            },
            protected,
        };
        offer.link(app)
    }
}

/// There is a link only while the relay is on.
pub fn answer(
    daemon: &Daemon,
    request: DaemonGetPairingOfferRequest,
) -> Result<SessionOutboundMessage, String> {
    let settings = settings::shown(&daemon.settings).map_err(|error| error.to_string())?;
    let relay = settings.relay.filter(|relay| relay.enabled);
    let link = relay.as_ref().map(|relay| {
        let protected = relay.require_protected_security != Some(false);
        let app = &daemon.settings.app();
        daemon
            .pairing
            .link(&daemon.identity.server_id, app, protected)
    });
    let payload = DaemonGetPairingOfferResponsePayload {
        request_id: request.request_id,
        qr: Some(link.as_deref().and_then(qr::drawn)),
        url: link.unwrap_or_default(),
        relay_enabled: relay.is_some(),
        extra: Default::default(),
    };
    Ok(SessionOutboundMessage::DaemonGetPairingOfferResponse(
        Box::new(DaemonGetPairingOfferResponse {
            r#type: Default::default(),
            payload,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_names_the_daemon_and_its_relay() {
        let pairing = Pairing {
            public_key: PublicKey("key".into()),
            relay: RelayPlace {
                endpoint: "relay.example:443".into(),
                use_tls: true,
            },
        };
        let link = pairing.link("srv_a", "https://app.example", true);
        assert!(link.starts_with("https://app.example/#offer="));
        let offer = Offer::from_link(&link).unwrap().unwrap();
        assert_eq!(offer.server_id, "srv_a");
        assert_eq!(offer.public_key, "key");
        assert_eq!(offer.relay.endpoint, "relay.example:443");
        assert_eq!(offer.relay.use_tls, Some(true));
        assert!(offer.protected);
        let link = pairing.link("srv_a", "https://app.example", false);
        assert!(!Offer::from_link(&link).unwrap().unwrap().protected);
    }
}
