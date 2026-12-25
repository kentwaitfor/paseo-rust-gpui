//! Calls in groups, from browser tests of the original, `tool-call-overview-sheet.spec.ts`.

use super::*;

/// The first call of the turn that runs.
const FIRST: i64 = 19;

fn calls(count: i64) -> Vec<Row> {
    let call = |at| shell(at, 9, &format!("echo {at}"), "a");
    (FIRST..FIRST + count).map(call).collect()
}

fn group() -> Name {
    row_name(names::group, FIRST)
}

fn call(at: i64) -> Name {
    row_name(names::call, at)
}

fn press(chat: &mut Chat, name: &Name) {
    chat.driver.click(&names::toggle(name));
    chat.settle();
}

/// Whether a call is in view inside the open group.
fn is_in_view(chat: &mut Chat, at: i64) -> bool {
    let inside = chat.place(&names::details(&group()));
    let own = chat.driver.find(&call(at));
    own.is_some_and(|own| own.top() >= inside.top() && own.bottom() <= inside.bottom())
}

#[test]
fn a_closed_call_becomes_a_closed_group_in_its_place() {
    let mut chat = Chat::open(DESKTOP, running(calls(1)));
    let before = chat.place(&call(FIRST));
    chat.show(running(calls(2)));
    assert_eq!(chat.place(&group()), before);
    assert!(!chat.has(&call(FIRST)));
}

#[test]
fn a_group_that_closes_keeps_its_calls_open() {
    let mut chat = Chat::open(DESKTOP, running(calls(1)));
    press(&mut chat, &call(FIRST));
    chat.show(running(calls(2)));
    press(&mut chat, &group());
    assert!(!chat.has(&call(FIRST)));
    press(&mut chat, &group());
    assert!(chat.has(&names::details(&call(FIRST))));
}

#[test]
fn a_high_group_shows_its_latest_call_and_keeps_what_is_read() {
    let last = FIRST + 15;
    let mut chat = Chat::open(DESKTOP, running(calls(16)));
    press(&mut chat, &group());
    chat.scroll(-2000.);
    let inside = chat.place(&names::details(&group()));
    assert_eq!(inside.size.height, px(460.));
    assert!(is_in_view(&mut chat, last) && !is_in_view(&mut chat, FIRST));

    chat.scroll_at(f32::from(inside.center().y), 2000.);
    assert!(is_in_view(&mut chat, FIRST));
    let before = chat.place(&names::toggle(&call(FIRST)));
    for _ in 0..2 {
        press(&mut chat, &call(FIRST));
        assert_eq!(chat.place(&names::toggle(&call(FIRST))), before);
    }

    chat.show(running(calls(17)));
    assert!(is_in_view(&mut chat, last + 1), "it follows");
    press(&mut chat, &group());
    press(&mut chat, &group());
    assert!(is_in_view(&mut chat, last + 1), "it opens at its end");

    chat.scroll(-2000.);
    chat.scroll_at(f32::from(inside.center().y), 2000.);
    press(&mut chat, &call(FIRST));
    chat.show(running(calls(18)));
    assert!(chat.has(&names::details(&call(FIRST))));
    assert!(!is_in_view(&mut chat, last + 2), "somebody reads");
}

#[test]
fn a_long_thought_scrolls_inside_its_group() {
    let long: Vec<_> = (0..80).map(|at| format!("Long reasoning {at}")).collect();
    let mut rows = calls(2);
    rows.push(thought(FIRST + 2, 9, &long.join("\n")));
    let mut chat = Chat::open(DESKTOP, running(rows));
    press(&mut chat, &group());
    let own = call(FIRST + 2);
    let before = chat.place(&names::toggle(&own)).size;
    press(&mut chat, &own);
    assert!(chat.place(&own).size.height <= px(460.));
    assert_eq!(chat.place(&names::toggle(&own)).size, before);
    press(&mut chat, &own);
    assert!(!chat.has(&names::details(&own)));
}
