//! The chat, used without a window.

mod sample;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Bounds, Entity, Pixels, PlatformInput, ScrollDelta, ScrollEvent, Size, point, px, size,
};
use paseo_chat_view::{ChatEvent, ChatView, Feed, names};
use paseo_client::Failure;
use paseo_client::chats::Load;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use sample::{at, change, feed, prompt, reply, turns, working};

const DESKTOP: Size<Pixels> = size(px(900.), px(700.));
const PHONE: Size<Pixels> = size(px(390.), px(700.));
const FRAME: Duration = Duration::from_millis(16);

struct Chat {
    driver: Driver,
    view: Entity<ChatView>,
    asked: Rc<Cell<usize>>,
}

impl Chat {
    fn open(size: Size<Pixels>, feed: Feed) -> Self {
        let asked = Rc::new(Cell::new(0));
        let mut entity = None;
        let mut driver = Driver::open(size, Preference::Auto, |_, cx| {
            let view = ChatView::new(feed, |_| at(100_000), cx);
            let asked = asked.clone();
            cx.subscribe_self(move |_, ChatEvent::LoadOlder, _| asked.set(asked.get() + 1))
                .detach();
            entity = Some(cx.entity());
            view
        });
        driver.wait(FRAME);
        driver.wait(FRAME);
        let view = entity.expect("it was opened");
        Self {
            driver,
            view,
            asked,
        }
    }

    fn show(&mut self, feed: Feed) {
        self.driver
            .update(|_, cx| self.view.update(cx, |view, cx| view.show(feed, cx)));
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.driver.wait(FRAME);
        }
    }

    /// Turns the wheel. More than zero goes up.
    fn scroll(&mut self, by: f32) {
        self.driver.update(|window, cx| {
            let event = ScrollEvent {
                position: point(px(200.), px(300.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(by))),
                ..ScrollEvent::default()
            };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        });
        self.settle();
    }

    #[track_caller]
    fn place(&mut self, name: &Name) -> Bounds<Pixels> {
        let place = self.driver.find(name);
        place.unwrap_or_else(|| panic!("there is no {}", name.as_str()))
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }
}

fn question(turn: i64) -> Name {
    names::prompt(&format!("row-{}", turn * 2))
}

fn answer(turn: i64) -> Name {
    names::reply(&format!("row-{}", turn * 2 + 1))
}

#[test]
fn an_empty_chat_says_so() {
    let mut chat = Chat::open(DESKTOP, feed(vec![]));
    assert!(chat.has(&names::EMPTY));
    assert!(!chat.has(&names::TO_END));
    chat.show(feed(turns(1..2)));
    assert!(!chat.has(&names::EMPTY));
    assert!(chat.has(&question(1)));
}

#[test]
fn rows_stand_in_a_column() {
    for (window, left, right) in [(DESKTOP, 48., 852.), (PHONE, 16., 374.)] {
        let mut chat = Chat::open(window, feed(turns(1..2)));
        let answer = chat.place(&answer(1));
        assert_eq!((answer.left(), answer.right()), (px(left), px(right)));
        let question = chat.place(&question(1));
        assert_eq!(question.right(), px(right));
        assert_eq!(
            question.top(),
            px(48.),
            "after the space for older messages"
        );
    }
}

#[test]
fn it_opens_at_the_end_and_stays_there() {
    let mut chat = Chat::open(DESKTOP, feed(turns(1..9)));
    let end = |chat: &mut Chat, turn: i64| chat.place(&answer(turn)).bottom();
    let first = end(&mut chat, 8);
    assert!(first < px(700.) && first > px(500.), "{first:?}");
    chat.show(feed(turns(1..10)));
    assert_eq!(end(&mut chat, 9), first);
    assert!(!chat.has(&names::TO_END));
}

#[test]
fn who_reads_above_is_not_moved_by_what_comes_in() {
    let mut chat = Chat::open(DESKTOP, feed(turns(1..9)));
    chat.scroll(400.);
    let before = chat.place(&question(6));
    chat.show(feed(turns(1..10)));
    assert_eq!(chat.place(&question(6)), before);

    let button = chat.place(&names::TO_END);
    assert_eq!(
        button,
        Bounds::new(point(px(426.), px(636.)), size(px(48.), px(48.)))
    );
    chat.driver.click(&names::TO_END);
    chat.settle();
    assert!(chat.place(&answer(9)).bottom() < px(700.));
    chat.driver.wait(Duration::from_millis(250));
    chat.driver.wait(FRAME);
    assert!(!chat.has(&names::TO_END));

    chat.show(feed(turns(1..11)));
    assert!(
        chat.place(&answer(10)).bottom() < px(700.),
        "it follows again"
    );
}

#[test]
fn it_follows_again_after_scrolling_back_to_the_end() {
    let mut chat = Chat::open(DESKTOP, feed(turns(1..9)));
    chat.scroll(400.);
    chat.scroll(-1000.);
    chat.show(feed(turns(1..10)));
    assert!(chat.place(&answer(9)).bottom() < px(700.));
}

#[test]
fn older_rows_come_in_above_without_moving_the_others() {
    let older = change(&feed(turns(20..30)), |open| open.has_older = true);
    let mut chat = Chat::open(DESKTOP, older.clone());
    assert_eq!(chat.asked.get(), 0, "it is far from the start");
    chat.scroll(5000.);
    assert_eq!(chat.asked.get(), 1);
    chat.show(change(&older, |open| open.older = Load::Loading));
    assert!(chat.has(&names::OLDER_SPINNER));
    let before = chat.place(&question(20)).top();
    chat.show(feed(turns(10..30)));
    let after = chat.place(&question(20)).top();
    assert_eq!(after, before);
    assert!(chat.has(&answer(19)));
    assert_eq!(chat.asked.get(), 1);
}

#[test]
fn a_failure_can_be_tried_again() {
    let older = change(&feed(turns(20..30)), |open| open.has_older = true);
    let mut chat = Chat::open(DESKTOP, older.clone());
    chat.scroll(5000.);
    chat.show(change(&older, |open| open.older = Load::Loading));
    let failed = Load::Failed(Failure::TimedOut("It took too long".into()));
    chat.show(change(&older, |open| open.older = failed));
    assert_eq!(chat.asked.get(), 1, "not by itself");
    chat.driver.click(&names::OLDER_RETRY);
    chat.settle();
    assert_eq!(chat.asked.get(), 2);
}

#[test]
fn a_long_chat_starts_with_its_last_rows() {
    let mut chat = Chat::open(DESKTOP, feed(turns(1..100)));
    let mut looks = 0;
    while !chat.has(&question(1)) {
        chat.scroll(3000.);
        looks += 1;
        assert!(looks < 40, "it never gets to the start");
    }
    assert!(looks > 3, "all was there at once");
    assert_eq!(chat.asked.get(), 0, "the daemon has nothing more");
}

#[test]
fn a_long_prompt_shows_more_and_less() {
    let long = "A line of a long prompt.\n".repeat(40);
    let mut rows = turns(1..4);
    rows.extend([prompt(8, 4, &long), reply(9, 4, "Done.")]);
    let mut chat = Chat::open(DESKTOP, feed(rows));
    let (own, more) = (names::prompt("row-8"), names::more("row-8"));
    let short = chat.place(&own).size.height;
    let before = chat.place(&more).top();
    chat.driver.click(&more);
    chat.settle();
    assert!(chat.place(&own).size.height > short + px(400.));
    assert_eq!(chat.place(&more).top(), before, "it stays below the mouse");
    chat.driver.click(&more);
    chat.settle();
    assert_eq!(chat.place(&own).size.height, short);
    assert_eq!(chat.place(&more).top(), before);
}

#[test]
fn a_running_turn_says_for_how_long() {
    let running = working(feed(turns(1..3)), 2, Duration::from_secs(5));
    let mut chat = Chat::open(DESKTOP, running);
    assert!(chat.has(&names::WORKING));
    assert!(chat.has(&names::WORKING_ELAPSED));
    chat.show(feed(turns(1..3)));
    assert!(!chat.has(&names::WORKING));
    assert!(chat.has(&names::copy_turn("row-5")) || chat.has(&names::footer("row-5")));
}

#[test]
fn the_mouse_shows_when_a_turn_ended() {
    let mut chat = Chat::open(DESKTOP, feed(turns(1..2)));
    let label = names::turn_time("row-3");
    let heard = chat.driver.heard(&label).expect("a label");
    assert_eq!(
        heard.label.as_deref(),
        Some("Worked for 1s, ended 12:00 AM")
    );
    assert!(chat.has(&names::prompt_time("row-2")));
}

#[test]
fn copying_puts_the_text_on_the_clipboard() {
    let mut chat = Chat::open(DESKTOP, feed(turns(1..2)));
    let question = chat.place(&question(1)).center();
    chat.driver.move_mouse(question);
    chat.driver.click(&names::copy_prompt("row-2"));
    let copied = chat.driver.update(|_, cx| cx.read_from_clipboard());
    assert_eq!(
        copied.and_then(|item| item.text()).as_deref(),
        Some("Question 1")
    );
}

#[test]
fn the_scrollbar_is_for_the_mouse() {
    let mut chat = Chat::open(PHONE, feed(turns(1..9)));
    assert!(!chat.has(&names::SCROLLBAR));
    chat.driver.resize(DESKTOP);
    chat.settle();
    let thumb = chat.place(&names::SCROLLBAR_GRAB);
    assert_eq!(thumb.bottom(), px(700.));
}
