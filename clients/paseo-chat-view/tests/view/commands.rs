//! The commands of an agent in what it writes.

use super::*;

fn said(text: &str) -> Feed {
    let mut feed = feed(vec![prompt(2, 1, "`/review`"), reply(3, 1, text)]);
    let known = Arc::make_mut(&mut feed.known);
    known.folder = Some("/project".into());
    known.commands = vec!["review".into()];
    feed
}

/// What a press on the start of a text asks for.
fn pressed(feed: Feed, name: &Name, right: f32) -> Vec<String> {
    let mut chat = Chat::open(DESKTOP, feed);
    let own = chat.place(name);
    chat.driver
        .click_at(point(own.left() + px(right), own.top() + px(24.)));
    chat.settle();
    chat.files.take()
}

#[test]
fn a_command_in_a_reply_is_a_link() {
    let reply = answer(1);
    assert_eq!(pressed(said("`/review`"), &reply, 20.), ["write /review"]);
    assert_eq!(
        pressed(said("[look](/review)"), &reply, 8.),
        ["write /review"]
    );
    // The provider has no such commands, so these are paths.
    assert_eq!(pressed(said("[look](/other)"), &reply, 8.), ["/other"]);
    assert_eq!(pressed(said("`/other`"), &reply, 20.), ["/other"]);
    assert!(pressed(said("/review"), &reply, 20.).is_empty(), "no code");
}

#[test]
fn a_command_that_the_user_wrote_is_no_link() {
    assert!(pressed(said("Yes."), &question(1), 24.).is_empty());
}

#[test]
fn commands_that_come_later_are_links_too() {
    let mut before = said("`/review`");
    Arc::make_mut(&mut before.known).commands.clear();
    let mut chat = Chat::open(DESKTOP, before);
    let own = chat.place(&answer(1));
    let place = point(own.left() + px(20.), own.top() + px(24.));
    chat.driver.click_at(place);
    assert_eq!(chat.files.take(), ["/review"], "a path");
    chat.show(said("`/review`"));
    chat.driver.click_at(place);
    assert_eq!(chat.files.take(), ["write /review"]);
}
