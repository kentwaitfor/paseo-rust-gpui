//! Older rows that come in, from browser tests of the original, `agent-timeline-pagination.spec.ts`.

use super::*;

/// The last turns of a longer chat.
fn last(turns_of: std::ops::Range<i64>) -> Feed {
    change(&feed(turns(turns_of)), |open| open.has_older = true)
}

fn loading(feed: &Feed) -> Feed {
    change(feed, |open| open.older = Load::Loading)
}

#[test]
fn a_key_that_goes_to_the_start_asks_for_older_rows() {
    let mut chat = Chat::open(DESKTOP, last(20..30));
    let place = chat.place(&names::CHAT).center();
    chat.driver.click_at(place);
    chat.settle();
    assert_eq!(chat.asked.get(), 0);
    chat.driver.press("home");
    chat.settle();
    assert_eq!(chat.asked.get(), 1);
}

#[test]
fn older_rows_come_until_they_fill_the_chat() {
    let mut chat = Chat::open(DESKTOP, last(29..30));
    chat.scroll(5000.);
    assert_eq!(chat.asked.get(), 1);
    chat.show(loading(&last(29..30)));
    chat.show(last(28..30));
    assert_eq!(chat.asked.get(), 2, "the start is still in sight");
}

#[test]
fn who_reads_stays_there_when_both_ends_grow() {
    let mut chat = Chat::open(DESKTOP, last(20..30));
    chat.scroll(5000.);
    chat.show(loading(&last(20..30)));
    let before = chat.place(&question(20)).top();
    chat.show(loading(&last(20..32)));
    chat.show(last(10..33));
    assert_eq!(chat.place(&question(20)).top(), before);
    assert!(!chat.has(&names::OLDER_SPINNER));
}

#[test]
fn calls_that_come_in_above_a_group_do_not_move_what_is_read() {
    let calls = |from: i64| {
        let mut rows: Vec<_> = (from..40).map(|at| shell(at, 1, "ls", "files")).collect();
        rows.push(reply(40, 1, "Done with the calls."));
        rows.extend(turns(30..33));
        let mut feed = feed(rows);
        feed.open = change(&feed, |open| open.has_older = from > 1).open;
        feed
    };
    let mut chat = Chat::open(DESKTOP, calls(36));
    chat.scroll(9000.);
    let below = names::reply("row-40");
    let before = chat.place(&below).top();
    chat.show(loading(&calls(36)));
    chat.show(calls(1));
    assert_eq!(chat.place(&below).top(), before);
}
