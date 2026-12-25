//! What other agents wrote to this one.

use paseo_chat_view::Colleague;

use super::*;
use crate::sample::received;

fn message() -> Name {
    row_name(names::prompt, 3)
}

fn sender() -> Name {
    row_name(names::sender, 3)
}

fn with(title: Option<&str>) -> Feed {
    let from = json!({ "id": "other", "title": title });
    let long = received(3, 2, "I read what you changed.", &from);
    let mut feed = feed(vec![prompt(1, 1, "Go"), reply(2, 1, "Done"), long]);
    let mut known = Known::default();
    let other = Colleague {
        title: None,
        provider: "claude".into(),
    };
    known.agents.insert("other".into(), other);
    feed.known = Arc::new(known);
    feed
}

fn says(chat: &mut Chat) -> Option<String> {
    chat.driver.heard(&sender()).and_then(|line| line.label)
}

#[test]
fn a_message_tells_who_wrote_it_and_leads_there() {
    let mut chat = Chat::open(DESKTOP, with(Some("Reviewer")));
    assert_eq!(says(&mut chat).as_deref(), Some("Sent by Reviewer"));
    assert!(!chat.has(&row_name(names::sender, 1)));
    let (line, whole) = (chat.place(&sender()), chat.place(&message()));
    assert_eq!((line.top(), line.size.height), (whole.top(), px(28.)));
    assert_eq!(line.right(), whole.right());
    chat.driver.click(&sender());
    assert_eq!(*chat.files.borrow(), ["other"]);
}

#[test]
fn the_name_that_an_agent_has_now_comes_first() {
    let mut feed = with(Some("Before"));
    let mut known = Known::clone(&feed.known);
    known.agents.get_mut("other").expect("it is known").title = Some("Now".into());
    feed.known = Arc::new(known);
    let mut chat = Chat::open(DESKTOP, feed);
    assert_eq!(says(&mut chat).as_deref(), Some("Sent by Now"));
    chat.show(with(None));
    assert_eq!(says(&mut chat).as_deref(), Some("Sent by other"));
}

#[test]
fn a_long_name_stays_on_one_line_on_a_phone() {
    let title = "Reviewer checking the compact chat timeline and sender attribution";
    for width in [390., 320.] {
        let mut chat = Chat::open(size(px(width), px(740.)), with(Some(title)));
        let line = chat.place(&sender());
        assert_eq!(line.size.height, px(32.));
        assert!(line.left() >= px(0.) && line.right() <= px(width));
        assert_eq!(line.right(), chat.place(&message()).right());
    }
}

#[test]
fn a_selection_goes_through_a_message_of_another_agent() {
    let mut chat = Chat::open(DESKTOP, with(Some("Reviewer")));
    let (first, last) = (
        chat.place(&row_name(names::prompt, 1)),
        chat.place(&message()),
    );
    // Above the text are the line, and the space inside the bubble.
    let end = point(last.right() - px(17.), last.top() + px(28. + 16. + 10.));
    let start = point(first.right() - px(40.), first.top() + px(16. + 10.));
    let copied = select(&mut chat, start, end, 1);
    assert!(
        copied.ends_with("Done\n\nI read what you changed."),
        "{copied}"
    );
}
