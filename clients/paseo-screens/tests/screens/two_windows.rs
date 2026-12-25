//! Another window of the app keeps things in the same place.

use super::*;

/// What a second window wrote to agent "b" a moment ago.
fn write_elsewhere(app: &mut App, text: &str) {
    app.driver.update(|_, cx| {
        let storage = storage(cx);
        let kept = storage.read("paseo-drafts");
        let mut kept: Value = kept.map_or_else(
            || json!({ "version": 5, "state": { "drafts": {}, "createModalDraft": null } }),
            |kept| serde_json::from_str(&kept).expect("JSON"),
        );
        let now = u64::try_from(jiff::Timestamp::now().as_millisecond()).expect("after 1970");
        kept["state"]["drafts"]["agent:host:b"] = json!({
            "input": { "text": text, "attachments": [] },
            "lifecycle": "active", "updatedAt": now, "version": 1,
        });
        storage.write("paseo-drafts", &kept.to_string());
    });
}

#[test]
fn what_is_written_in_another_window_stays() {
    let mut app = App::open_chat(Turn::default());
    write_elsewhere(&mut app, "From there");
    app.driver.type_text("From here");
    app.driver.wait(Duration::from_secs(1));
    let kept = app.driver.update(|_, cx| storage(cx).read("paseo-drafts"));
    let kept: Value = serde_json::from_str(&kept.expect("it is kept")).expect("JSON");
    let text = |agent: &str| kept["state"]["drafts"][agent]["input"]["text"].clone();
    assert_eq!(text("agent:host:a"), "From here");
    assert_eq!(text("agent:host:b"), "From there");
}

#[test]
fn a_box_opens_with_what_another_window_has() {
    let mut app = App::open_chat(Turn::default());
    write_elsewhere(&mut app, "From there");
    app.driver.click(&agent_tab("b"));
    app.load("b", Status::Ready, true);
    assert_eq!(app.written(), "From there");
}
