//! Messages are sent as the user set it.

use super::*;

#[test]
fn messages_are_sent_as_the_user_set_it() {
    let mut app = App::open_chat(Turn::Open(OpenTurn::default()));
    let label = |app: &mut App| {
        app.driver
            .heard(&composer::SEND)
            .and_then(|send| send.label)
    };
    app.driver.type_text("Go");
    assert_eq!(label(&mut app).as_deref(), Some("Send and steer"));
    let sending = Sending {
        behavior: SendBehavior::Interrupt,
        key: SendKey::WithCommand,
    };
    app.driver.update(|_, cx| sending.set(cx));
    assert_eq!(label(&mut app).as_deref(), Some("Send and interrupt"));
    app.driver.press("enter");
    assert_eq!(app.written(), "Go\n");
    app.queue("a", &["one"]);
    app.driver.click(&composer::send_now("one"));
    assert_eq!(app.asked.take(), ["interrupt a one"]);
}
