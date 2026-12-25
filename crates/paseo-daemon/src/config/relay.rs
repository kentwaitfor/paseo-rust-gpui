//! Where this daemon finds the relay, and where clients outside find this daemon.

use anyhow::bail;
use serde_json::Value;

use super::{is_off, is_on, text_at};

#[derive(Debug, Clone, PartialEq)]
pub struct RelayPlace {
    /// The relay's host and port.
    pub endpoint: String,
    pub use_tls: bool,
}

#[derive(Debug, PartialEq)]
pub struct RelaySettings {
    /// Whether the daemon connects to the relay when it starts.
    pub enabled: bool,
    /// The daemon was started with the choice, so that clients cannot change it.
    pub is_fixed: bool,
    /// How the daemon itself reaches the relay.
    pub own: RelayPlace,
    /// How clients outside have to name it.
    pub public: RelayPlace,
}

impl RelaySettings {
    /// In Paseo a home folder that says nothing about the relay has it on. Here it is off, so that
    /// nobody gets a connection to the outside without having asked for it.
    pub fn read(saved: &Value, variable: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let text = |name: &str, key: &str| {
            variable(name).or_else(|| text_at(saved, &format!("/daemon/relay/{key}")))
        };
        let switch = |name: &str, key: &str| match variable(name) {
            // Reading a mistake as "off" would silently leave the connection to the relay open.
            Some(chosen) if !chosen.trim().is_empty() => match chosen.trim() {
                on if is_on(on) => Ok(Some(true)),
                off if is_off(off) => Ok(Some(false)),
                _ => bail!(
                    "Invalid {name} value {chosen:?}. Use true, false, 1, 0, yes, no, on, or off."
                ),
            },
            _ => Ok(saved["daemon"]["relay"][key].as_bool()),
        };
        if saved["daemon"]["relay"]["requireProtectedSecurity"] == false {
            tracing::warn!(
                "daemon.relay.requireProtectedSecurity has no effect: this daemon does not have the \
                 encryption for the relay from before Paseo 0.13.0"
            );
        }
        // The daemon itself may reach the relay in another way, and clients then do so too unless
        // the user says otherwise.
        let own = text("PASEO_RELAY_ENDPOINT", "endpoint");
        let own = own.unwrap_or_else(|| paseo_relay::HOSTED.into());
        let own_tls = switch("PASEO_RELAY_USE_TLS", "useTls")?;
        let own_tls = own_tls.unwrap_or(own == paseo_relay::HOSTED);
        let use_tls = switch("PASEO_RELAY_PUBLIC_USE_TLS", "publicUseTls")?;
        let public = text("PASEO_RELAY_PUBLIC_ENDPOINT", "publicEndpoint");
        // Unlike the switches above, a mistake here counts as nothing.
        let chosen = variable("PASEO_RELAY_ENABLED").and_then(|text| match text.trim() {
            text if is_on(text) => Some(true),
            text if is_off(text) => Some(false),
            _ => None,
        });
        let saved = saved["daemon"]["relay"]["enabled"].as_bool();
        Ok(Self {
            enabled: chosen.or(saved).unwrap_or(false),
            is_fixed: chosen.is_some(),
            public: RelayPlace {
                endpoint: public.unwrap_or_else(|| own.clone()),
                use_tls: use_tls.unwrap_or(own_tls),
            },
            own: RelayPlace {
                endpoint: own,
                use_tls: own_tls,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(relay: Value, set: &[(&str, &str)]) -> anyhow::Result<(String, bool)> {
        let saved = json!({ "daemon": { "relay": relay } });
        let place = all(&saved, set)?.public;
        Ok((place.endpoint, place.use_tls))
    }

    fn all(saved: &Value, set: &[(&str, &str)]) -> anyhow::Result<RelaySettings> {
        RelaySettings::read(saved, |name| {
            let found = set.iter().find(|(known, _)| *known == name)?;
            Some(found.1.into())
        })
    }

    #[test]
    fn it_is_on_only_if_somebody_said_so() {
        let is_on = |relay: Value, set: &[_]| {
            let read = all(&json!({ "daemon": { "relay": relay } }), set).unwrap();
            (read.enabled, read.is_fixed)
        };
        assert_eq!(is_on(json!({}), &[]), (false, false));
        assert_eq!(is_on(json!({ "enabled": true }), &[]), (true, false));
        let variable = |text| [("PASEO_RELAY_ENABLED", text)];
        assert_eq!(is_on(json!({}), &variable(" On ")), (true, true));
        assert_eq!(
            is_on(json!({ "enabled": true }), &variable("0")),
            (false, true)
        );
        assert_eq!(
            is_on(json!({ "enabled": true }), &variable("x")),
            (true, false)
        );
    }

    #[test]
    fn the_daemon_can_have_a_way_of_its_own() {
        let saved =
            json!({ "endpoint": "near:80", "publicEndpoint": "far:443", "publicUseTls": true });
        let read = all(&json!({ "daemon": { "relay": saved } }), &[]).unwrap();
        assert_eq!((&*read.own.endpoint, read.own.use_tls), ("near:80", false));
        assert_eq!(
            (&*read.public.endpoint, read.public.use_tls),
            ("far:443", true)
        );
    }

    #[test]
    fn it_is_paseos_relay_unless_the_user_names_another() {
        let place = |relay, set: &[_]| read(relay, set).unwrap();
        let is = |endpoint: &str, tls| (endpoint.to_owned(), tls);
        assert_eq!(place(json!({}), &[]), is("relay.paseo.sh:443", true));
        let own = json!({ "endpoint": "own:80" });
        assert_eq!(place(own.clone(), &[]), is("own:80", false));
        let tls = ("PASEO_RELAY_USE_TLS", " Yes ");
        assert_eq!(place(own.clone(), &[tls]), is("own:80", true));
        let outside = ("PASEO_RELAY_PUBLIC_ENDPOINT", "out:443");
        assert_eq!(place(own.clone(), &[tls, outside]), is("out:443", true));
        let open = ("PASEO_RELAY_PUBLIC_USE_TLS", "off");
        assert_eq!(place(own, &[tls, outside, open]), is("out:443", false));
        let saved = json!({ "endpoint": "a:1", "publicEndpoint": "b:2", "publicUseTls": true });
        assert_eq!(place(saved.clone(), &[]), is("b:2", true));
        let blank = ("PASEO_RELAY_PUBLIC_USE_TLS", " ");
        assert_eq!(place(saved, &[blank]), is("b:2", true));
    }

    #[test]
    fn a_mistake_in_a_switch_stops_the_daemon() {
        let error = read(json!({}), &[("PASEO_RELAY_USE_TLS", "ture")]).unwrap_err();
        let expected = "Invalid PASEO_RELAY_USE_TLS value \"ture\". Use true, false, 1, 0, yes, no, on, or off.";
        assert_eq!(error.to_string(), expected);
    }
}
