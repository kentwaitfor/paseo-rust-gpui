//! wire-schema: every message in the recordings of the original has to survive being read and
//! written by these types, with nothing lost, added or changed.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use paseo_protocol::{ClientFrame, DaemonFrame, decode, encode};
use serde_json::Value;

fn round_trip(from_client: bool, json: &str) -> Result<String, String> {
    fn run<T: paseo_protocol::SchemaRoot + serde::de::DeserializeOwned + serde::Serialize>(
        json: &str,
    ) -> Result<String, String> {
        let decoded = decode::<T>(json).map_err(|error| error.to_string())?;
        if !decoded.skipped.is_empty() {
            return Err(format!("skipped {:?}", decoded.skipped));
        }
        encode(&decoded.message).map_err(|error| error.to_string())
    }
    if from_client {
        run::<ClientFrame>(json)
    } else {
        run::<DaemonFrame>(json)
    }
}

/// Names each place where the written message is not what was read.
fn differences(at: &str, was: &Value, now: &Value, found: &mut BTreeSet<String>) {
    match (was, now) {
        (Value::Object(was), Value::Object(now)) => {
            for key in was.keys().chain(now.keys()) {
                let at = format!("{at}.{key}");
                match (was.get(key), now.get(key)) {
                    (Some(was), Some(now)) => differences(&at, was, now, found),
                    (Some(was), None) => _ = found.insert(format!("lost {at} = {was}")),
                    (None, _) => _ = found.insert(format!("added {at}")),
                }
            }
        }
        (Value::Array(was), Value::Array(now)) if was.len() == now.len() => {
            for (was, now) in was.iter().zip(now) {
                differences(&format!("{at}[]"), was, now, found);
            }
        }
        _ if was == now => {}
        _ => _ = found.insert(format!("changed {at}: {was} to {now}")),
    }
}

#[test]
fn recorded_messages_survive_a_round_trip() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../parity/captures");
    let mut messages = 0;
    let mut kinds = BTreeSet::new();
    let mut problems = BTreeSet::new();
    let releases = fs::read_dir(&root).expect("the recordings are in parity/captures");
    let scenarios =
        releases.flat_map(|release| fs::read_dir(release.unwrap().path()).into_iter().flatten());
    for scenario in scenarios
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
    {
        for file in ["recording-1.json", "recording-2.json"] {
            let path = scenario.join(file);
            let recording: Value =
                serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            for frame in recording["frames"].as_array().unwrap() {
                if frame["kind"] != "text" {
                    continue;
                }
                let original = &frame["data"];
                messages += 1;
                kinds.insert(
                    original["message"]["type"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                );
                let written = round_trip(frame["dir"] == "client", &original.to_string());
                match written.map(|json| serde_json::from_str::<Value>(&json).unwrap()) {
                    Ok(back) => {
                        let kind = original["message"]["type"]
                            .as_str()
                            .or(original["type"].as_str())
                            .unwrap_or("?");
                        differences(kind, original, &back, &mut problems);
                    }
                    Err(error) => {
                        problems.insert(format!("{}: {error}", path.display()));
                    }
                }
            }
        }
    }
    println!("{messages} messages of {} kinds", kinds.len());
    assert!(
        messages > 1_000,
        "only {messages} recorded messages were found"
    );
    let problems: Vec<_> = problems.into_iter().collect();
    assert!(
        problems.is_empty(),
        "{} kinds of difference:\n{}",
        problems.len(),
        problems.join("\n")
    );
}
