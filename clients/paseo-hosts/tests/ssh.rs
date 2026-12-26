//! Reads what `compare/record-ssh.mjs` gave to the original, for ways through SSH.

use paseo_hosts::{Connection, Registry, RemoteSsh, ServerId};
use serde_json::{Value, json};

const NOW: &str = "2026-12-25T09:00:00.000Z";

fn written(registry: &Registry) -> Value {
    serde_json::from_str(&registry.to_text()).unwrap()
}

/// As it would be kept.
fn kept(way: RemoteSsh) -> Value {
    let mut registry = Registry::default();
    let reached = paseo_hosts::Reached {
        server_id: ServerId::new("srv_one").unwrap(),
        label: None,
        connection: Connection::Ssh(way),
        password: None,
    };
    registry.keep(reached, NOW);
    written(&registry)[0]["connections"][0].take()
}

#[test]
fn it_reads_and_keeps_them_as_the_original_does() {
    // The usual port is the only difference.
    let stories = include_str!("original-ssh.jsonl").replace("6767", "6869");
    assert!(stories.lines().count() >= 400);
    for (number, story) in stories.lines().enumerate() {
        let story: Value = serde_json::from_str(story).unwrap();
        let typed = story["typed"].as_str().unwrap();
        let read = typed.parse().ok().map(kept);
        assert_eq!(
            json!(read),
            story["read"]["connection"],
            "story {number}: {typed:?}"
        );
        let registry = Registry::read(&story["kept"].to_string(), NOW).unwrap();
        assert_eq!(written(&registry), story["written"], "story {number}");
    }
}
