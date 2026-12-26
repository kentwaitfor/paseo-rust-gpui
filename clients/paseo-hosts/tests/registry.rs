//! Reads and extends the lists of hosts that `compare/record-registry.mjs` gave to the original.

use paseo_hosts::{Connection, Direct, Password, Reached, Registry, ServerId, Target};
use paseo_hosts::{DirectConnection, DirectUri};
use serde_json::Value;

const NOW: &str = "2026-12-25T09:00:00.000Z";

fn written(registry: &Registry) -> Value {
    serde_json::from_str(&registry.to_text()).unwrap()
}

fn reached(step: &Value) -> Reached {
    let text = |name: &str| step[name].as_str().map(str::to_owned);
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
            "way",
            "relay:2",
            "a-key",
            "other",
            "/box"
        ]
    );
    let ways = registry.unread_ways(registry.hosts()[0].server_id());
    assert_eq!(ways.collect::<Vec<_>>(), ["relay"]);
}
