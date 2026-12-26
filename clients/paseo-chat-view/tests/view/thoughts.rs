//! Thoughts that the user wants to see at once, from browser tests of the original, `turn-collapse.spec.ts`.

use paseo_chat::Display;
use paseo_chat_view::Shows;

use super::*;

const THOUGHT: i64 = 6;

/// A turn that is over, with a thought between its calls.
fn inspected(display: Display, thoughts: bool) -> Feed {
    let rows = vec![
        prompt(4, 2, "Look at it"),
        shell(5, 2, "ls", "a"),
        thought(THOUGHT, 2, "Need to find the scroll container.\n\n"),
        read(7, 2, "/a/b.rs", "x"),
        read(8, 2, "/a/c.rs", "y"),
        reply(9, 2, "Done."),
    ];
    let mut feed = feed(rows);
    feed.shows = Shows { display, thoughts };
    feed
}

fn details(at: i64) -> Name {
    names::details(&row_name(names::call, at))
}

fn press(chat: &mut Chat, name: &Name) {
    chat.driver.click(&names::toggle(name));
    chat.settle();
}

#[test]
fn a_thought_is_open_and_in_no_group() {
    for window in [DESKTOP, PHONE] {
        let mut chat = Chat::open(window, inspected(Display::Grouped, true));
        assert!(chat.has(&details(THOUGHT)));
        assert!(chat.has(&row_name(names::call, 5)), "a call alone");
        assert!(chat.has(&row_name(names::group, 7)));
        press(&mut chat, &row_name(names::call, THOUGHT));
        assert!(!chat.has(&details(THOUGHT)));
        assert!(!chat.has(&names::CALL_SHEET));
    }
}

#[test]
fn a_thought_in_a_group_waits_for_the_user() {
    let mut chat = Chat::open(DESKTOP, inspected(Display::Grouped, false));
    let group = row_name(names::group, 5);
    assert!(!chat.has(&row_name(names::call, THOUGHT)));
    press(&mut chat, &group);
    assert!(!chat.has(&details(THOUGHT)));
    press(&mut chat, &row_name(names::call, THOUGHT));
    assert!(chat.has(&details(THOUGHT)));
}

#[test]
fn thoughts_in_a_turn_that_opens_are_as_chosen() {
    for thoughts in [false, true] {
        let mut chat = Chat::open(DESKTOP, inspected(Display::Folded, thoughts));
        let line = names::turn("row-4");
        assert!(!chat.has(&row_name(names::call, THOUGHT)));
        press(&mut chat, &line);
        assert_eq!(chat.has(&details(THOUGHT)), thoughts);
        for at in [5, 7, 8] {
            assert!(chat.has(&row_name(names::call, at)), "{at} is in no group");
        }
        press(&mut chat, &line);
        assert!(!chat.has(&row_name(names::call, THOUGHT)));
    }
}

#[test]
fn an_open_chat_follows_another_choice() {
    let mut chat = Chat::open(DESKTOP, inspected(Display::Full, false));
    let below = |chat: &mut Chat| chat.place(&row_name(names::call, 7)).top();
    let before = below(&mut chat);
    chat.show(inspected(Display::Full, true));
    assert!(chat.has(&details(THOUGHT)));
    assert!(below(&mut chat) > before, "there is room for it");
    chat.show(inspected(Display::Folded, true));
    assert!(!chat.has(&row_name(names::call, 7)));
}
