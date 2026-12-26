//! Reads and extends the lists of hosts that `compare/record-registry.mjs` gave to the original.

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use paseo_hosts::{
    About, Connection, Direct, DirectConnection, DirectUri, Offer, Password, Question, Reached,
    Registry, Relayed, ServerId, Target,
};
use serde_json::{Value, json};

const NOW: &str = "2026-12-25T09:00:00.000Z";

fn written(registry: &Registry) -> Value {
    serde_json::from_str(&registry.to_text()).unwrap()
}

fn offer(step: &Value) -> Option<Offer> {
    let offer = step.get("offer")?.to_string();
    let link = BASE64_URL_SAFE_NO_PAD.encode(offer);
    Some(
        format!("https://app.example/#offer={link}")
            .parse()
            .unwrap(),
    )
}

/// In the original's form.
fn asked(question: Option<Question>) -> Value {
    let Some(question) = question else {
        return Value::Null;
    };
    let mut asked = json!({
        "id": 1,
        "serverId": question.server_id.as_str(),
        "keyFingerprint": question.fingerprint,
        "relayEndpoint": question.relay.to_string(),
    });
    match question.about {
        About::NewHost => asked["kind"] = "newHost".into(),
        About::ChangedConnection { label } => {
            asked["kind"] = "changedConnection".into();
            asked["savedLabel"] = label.into();
        }
        About::KeyChanged { label, fingerprint } => {
            asked["kind"] = "keyChanged".into();
            asked["savedLabel"] = label.into();
            asked["savedKeyFingerprint"] = fingerprint.into();
        }
    }
    asked
}

fn reached(step: &Value) -> Reached {
    let text = |name: &str| step[name].as_str().map(str::to_owned);
    if let Some(offer) = offer(step) {
        return Reached {
            server_id: offer.server_id.clone(),
            label: text("label"),
            connection: Relayed::from(&offer).into(),
            password: text("password").and_then(Password::new),
        };
    }
    let uri = format!("tcp://{}", text("endpoint").unwrap());
    let form = DirectConnection::Uri(DirectUri { uri, prompt: None });
    let Ok(Target::Direct { endpoint, .. }) = form.target() else {
        panic!("not an address: {step}");
    };
    Reached {
        server_id: ServerId::new(&text("serverId").unwrap()).unwrap(),
        label: text("label"),
        connection: Connection::Tcp(Direct {
            endpoint,
            use_tls: step["useTls"] == true,
        }),
        password: text("password").and_then(Password::new),
    }
}

#[test]
fn it_keeps_hosts_as_the_original_does() {
    let stories = include_str!("original-registry.jsonl");
    assert!(stories.lines().count() >= 300);
    for (number, story) in stories.lines().enumerate() {
        let story: Value = serde_json::from_str(story).unwrap();
        let mut registry = Registry::read(&story["kept"].to_string(), NOW).unwrap();
        assert_eq!(written(&registry), story["read"], "story {number}");
        for (place, step) in story["steps"].as_array().unwrap().iter().enumerate() {
            if let Some(offer) = offer(step) {
                let asks = asked(registry.question(&offer));
                assert_eq!(asks, step["asks"], "story {number}, step {place}");
            }
            registry.keep(reached(step), step["now"].as_str().unwrap());
            let now = written(&registry);
            assert_eq!(now, step["then"], "story {number}, step {place}");
        }
    }
}

#[test]
fn what_is_no_list_is_refused() {
    for text in ["", "{}", "null", "[", "\"text\""] {
        assert!(Registry::read(text, NOW).is_err(), "{text}");
    }
}

#[test]
fn it_tells_all_that_nobody_else_should_read() {
    let kept = r#"[
        {
            "serverId": "one",
            "password": "made up",
            "connections": [
                { "type": "directTcp", "endpoint": "box:1", "useTls": true },
                { "id": "way", "type": "relay", "relayEndpoint": "relay:2", "daemonPublicKeyB64": "a-key" }
            ]
        },
        { "serverId": "two", "later": 1, "password": "other", "connections": [{ "type": "directSocket", "path": "/box" }] }
    ]"#;
    let registry = Registry::read(kept, NOW).unwrap();
    assert_eq!(
        registry.secrets(),
        [
            "made up",
            "direct:box:1",
            "box:1",
            "relay:relay:2",
            "relay:2",
            "a-key",
            "other",
            "/box"
        ]
    );
}
