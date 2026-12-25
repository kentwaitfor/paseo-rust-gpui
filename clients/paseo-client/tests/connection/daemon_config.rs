//! How a client knows the settings of its daemon.

use std::sync::{Arc, Mutex};

use paseo_client::directory::Progress;
use paseo_client::questions::Failure;
use serde_json::{Value, json};

use crate::support::Rig;

fn config(archives: bool) -> Value {
    json!({ "mcp": { "injectIntoAgents": false }, "autoArchiveAfterMerge": archives })
}

/// The client follows the news, and the daemon agrees.
fn agree(rig: &mut Rig, daemon: usize) {
    let asked = rig.asked(daemon).clone();
    assert_eq!(asked["type"], "session.events.set_subscription.request");
    assert_eq!(asked["events"], json!(["status.daemon_config_changed"]));
    let answer = json!({
        "type": "session.events.set_subscription.response",
        "payload": { "requestId": asked["requestId"], "subscriptionId": format!("news-{daemon}") },
    });
    rig.say(daemon, &answer);
}

fn answer(rig: &mut Rig, daemon: usize, archives: bool) {
    let asked = rig.asked(daemon).clone();
    assert_eq!(asked["type"], "get_daemon_config_request");
    let payload = json!({ "requestId": asked["requestId"], "config": config(archives) });
    rig.say(
        daemon,
        &json!({ "type": "get_daemon_config_response", "payload": payload }),
    );
}

fn tell(rig: &mut Rig, daemon: usize, status: &str, config: &Value) {
    let payload = json!({
        "status": status, "config": config, "subscriptionId": format!("news-{daemon}"),
    });
    rig.say(daemon, &json!({ "type": "status", "payload": payload }));
}

fn archives(rig: &Rig) -> Option<bool> {
    let config = rig.config.shown().config.as_ref()?;
    config.auto_archive_after_merge
}

#[test]
fn it_asks_once_and_then_hears_of_changes() {
    let mut rig = Rig::connected();
    rig.follow_config();
    rig.follow_config();
    assert_eq!(rig.sent.len(), 1);
    assert_eq!(rig.config.shown().progress, Progress::Loading);
    agree(&mut rig, 0);
    answer(&mut rig, 0, false);
    assert_eq!(rig.config.shown().progress, Progress::Ready);
    assert_eq!(archives(&rig), Some(false));

    assert!(rig.config.take_changed());
    tell(&mut rig, 0, "daemon_config_changed", &config(false));
    assert!(!rig.config.take_changed(), "it is the same");
    tell(&mut rig, 0, "something_else", &config(true));
    tell(&mut rig, 0, "daemon_config_changed", &json!("nonsense"));
    assert_eq!(archives(&rig), Some(false));
    tell(&mut rig, 0, "daemon_config_changed", &config(true));
    assert_eq!(archives(&rig), Some(true));
    assert!(rig.config.take_changed());
}

#[test]
fn it_asks_again_after_a_new_connection() {
    let mut rig = Rig::connected();
    rig.follow_config();
    agree(&mut rig, 0);
    answer(&mut rig, 0, false);
    rig.close(0, Some(1006), "");
    assert_eq!(archives(&rig), Some(false), "it stays to see");
    rig.advance(2_000);
    assert_eq!(rig.attempts(), 2);
    rig.welcome(1);
    agree(&mut rig, 1);
    assert_eq!(archives(&rig), Some(false));
    answer(&mut rig, 1, true);
    assert_eq!(archives(&rig), Some(true));
}

#[test]
fn a_failure_shows_until_somebody_tries_again() {
    let mut rig = Rig::connected();
    rig.follow_config();
    agree(&mut rig, 0);
    let id = rig.asked(0)["requestId"].clone();
    let payload = json!({
        "requestId": id, "requestType": "get_daemon_config_request", "error": "no", "code": "x",
    });
    rig.say(0, &json!({ "type": "rpc_error", "payload": payload }));
    assert!(matches!(rig.config.shown().progress, Progress::Failed(_)));
    rig.follow_config();
    assert_eq!(rig.config.shown().progress, Progress::Loading);
    answer(&mut rig, 0, true);
    assert_eq!(archives(&rig), Some(true));
}

type Results = Arc<Mutex<Vec<(&'static str, Result<bool, Failure>)>>>;

/// Adds a profile to those that there are, unless there is one with that name.
fn add(rig: &mut Rig, results: &Results, name: &'static str) {
    let results = results.clone();
    rig.change_config(
        Box::new(move |config| {
            let profiles = config.terminal_profiles.iter().flatten();
            if profiles.clone().any(|one| one.id == name) {
                return None;
            }
            let new = json!({ "id": name, "name": name, "command": name });
            let mut all: Vec<_> = profiles.map(|one| json!(one)).collect();
            all.push(new);
            serde_json::from_value(json!({ "terminalProfiles": all })).ok()
        }),
        Box::new(move |result| results.lock().unwrap().push((name, result))),
    );
}

/// The names of the profiles that the daemon was asked to have.
fn wanted(rig: &Rig) -> Vec<String> {
    let asked = rig.asked(0);
    assert_eq!(asked["type"], "set_daemon_config_request");
    let profiles = asked["config"]["terminalProfiles"].as_array().unwrap();
    let names = profiles.iter().map(|one| one["id"].as_str().unwrap());
    names.map(Into::into).collect()
}

/// The daemon has the profiles now that it was asked to have.
fn write(rig: &mut Rig) {
    let asked = rig.asked(0).clone();
    let mut now = config(false);
    now["terminalProfiles"] = asked["config"]["terminalProfiles"].clone();
    let payload = json!({ "requestId": asked["requestId"], "config": now });
    rig.say(
        0,
        &json!({ "type": "set_daemon_config_response", "payload": payload }),
    );
}

#[test]
fn changes_wait_for_each_other() {
    let mut rig = Rig::connected();
    let results = Results::default();
    add(&mut rig, &results, "early");
    assert_eq!(*results.lock().unwrap(), [("early", Ok(false))]);
    results.lock().unwrap().clear();

    rig.follow_config();
    agree(&mut rig, 0);
    answer(&mut rig, 0, false);
    let sent = rig.sent.len();
    for name in ["one", "two", "one", "three"] {
        add(&mut rig, &results, name);
    }
    assert_eq!(rig.sent.len(), sent + 1, "the others wait");
    assert_eq!(wanted(&rig), ["one"]);
    write(&mut rig);
    assert_eq!(wanted(&rig), ["one", "two"]);
    write(&mut rig);
    assert_eq!(wanted(&rig), ["one", "two", "three"]);
    write(&mut rig);
    let shown = rig.config.shown().config.clone().unwrap();
    assert_eq!(shown.terminal_profiles.as_ref().unwrap().len(), 3);
    let done = [
        ("one", true),
        ("two", true),
        ("one", false),
        ("three", true),
    ];
    let done = done.map(|(name, is_written)| (name, Ok(is_written)));
    assert_eq!(*results.lock().unwrap(), done);
}

#[test]
fn a_change_that_fails_does_not_hold_up_the_next() {
    let mut rig = Rig::connected();
    let results = Results::default();
    rig.follow_config();
    agree(&mut rig, 0);
    answer(&mut rig, 0, false);
    add(&mut rig, &results, "one");
    add(&mut rig, &results, "two");
    let id = rig.asked(0)["requestId"].clone();
    let payload = json!({
        "requestId": id, "requestType": "set_daemon_config_request", "error": "no", "code": "x",
    });
    rig.say(0, &json!({ "type": "rpc_error", "payload": payload }));
    assert_eq!(wanted(&rig), ["two"]);
    // Nothing can be written without a connection.
    rig.close(0, Some(1006), "");
    let results = results.lock().unwrap();
    assert!(
        matches!(&results[..], [("one", Err(_)), ("two", Err(_))]),
        "{results:?}"
    );
}
