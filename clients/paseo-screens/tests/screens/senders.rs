//! Messages between agents.

use super::*;

use paseo_client::chat::{Content, ToolCall, ToolStatus};

use super::rewind::{ROW, show_row};

/// The chat with `a` has a message from `b`, which works in the other workspace.
fn opened(server: Option<&str>) -> App {
    let mut app = App::open(WIDE);
    let none = json!({});
    let there = json!({ "title": "Reviewer" });
    app.tell(vec![agent("a", "one", &none), agent("b", "two", &there)]);
    app.driver.click(&row("one"));
    let message = json!({
        "event": "message",
        "sender": { "id": "b", "serverId": server },
        "text": "Done",
    });
    let detail = json!({ "type": "plain_text" });
    let call = ToolCall {
        provider: "mock".into(),
        call_id: "call".into(),
        name: "agent_message".into(),
        mcp: None,
        status: ToolStatus::Completed,
        detail: serde_json::from_value(detail).expect("details"),
        metadata: None,
        agent_message: Some(serde_json::from_value(message).expect("a message")),
    };
    show_row(&mut app, Content::ToolCall(Box::new(call)));
    app.asked.take();
    app
}

#[test]
fn a_message_leads_to_the_agent_that_wrote_it() {
    for server in [None, Some("host")] {
        let mut app = opened(server);
        let line = app.driver.heard(&chat::sender(ROW)).expect("it is there");
        assert_eq!(line.label.as_deref(), Some("Sent by Reviewer"));
        app.driver.click(&chat::sender(ROW));
        assert!(app.asked.take().contains(&"view b".to_owned()));
    }
}

#[test]
fn an_agent_of_another_host_is_out_of_reach() {
    let mut app = opened(Some("elsewhere"));
    app.driver.click(&chat::sender(ROW));
    assert_eq!(app.asked.take(), [""; 0]);
}
