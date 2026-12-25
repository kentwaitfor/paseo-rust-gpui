//! The chat, used without a window.

mod sample;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Bounds, Entity, Pixels, PlatformInput, ScrollDelta, ScrollEvent, Size, point, px, size,
};
use paseo_chat_view::{ChatEvent, ChatView, Feed, names};
use paseo_client::Failure;
use paseo_client::chat::{Row, ToolStatus};
use paseo_client::chats::Load;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use sample::{at, call, change, feed, notes, prompt, read, reply, shell, thought, turns, working};
use serde_json::json;

const DESKTOP: Size<Pixels> = size(px(900.), px(700.));
const PHONE: Size<Pixels> = size(px(390.), px(700.));
const FRAME: Duration = Duration::from_millis(16);

struct Chat {
    driver: Driver,
    view: Entity<ChatView>,
    asked: Rc<Cell<usize>>,
    /// That it wanted to show.
    files: Rc<RefCell<Vec<String>>>,
}

impl Chat {
    fn open(size: Size<Pixels>, feed: Feed) -> Self {
        Self::open_as(size, feed, |view| view)
    }

    fn open_as(size: Size<Pixels>, feed: Feed, made: fn(ChatView) -> ChatView) -> Self {
        let asked = Rc::new(Cell::new(0));
        let files = Rc::<RefCell<Vec<String>>>::default();
        let mut entity = None;
        let mut driver = Driver::open(size, Preference::Auto, |_, cx| {
            let view = made(ChatView::new(feed, |_| at(100_000), cx));
            let (asked, wanted) = (asked.clone(), files.clone());
            cx.subscribe_self(move |_, event, _| match event {
                ChatEvent::LoadOlder => asked.set(asked.get() + 1),
                ChatEvent::OpenFile(path) => wanted.borrow_mut().push(path.clone()),
                ChatEvent::Answer { .. } => {}
            })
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
            files,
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
        self.scroll_at(300., by);
    }

    fn scroll_at(&mut self, y: f32, by: f32) {
        self.driver.update(|window, cx| {
            let event = ScrollEvent {
                position: point(px(200.), px(y)),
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
fn what_floats_over_the_end_hides_nothing() {
    let mut plain = Chat::open(DESKTOP, feed(turns(1..9)));
    let mut below = Chat::open_as(DESKTOP, feed(turns(1..9)), ChatView::below_a_bar);
    let end = |chat: &mut Chat| chat.place(&answer(8)).bottom();
    // The footer of the turn has room for the rest below it, as in Paseo.
    assert_eq!(end(&mut plain) - end(&mut below), px(30.));
    let button = |chat: &mut Chat| {
        chat.scroll(400.);
        chat.place(&names::TO_END).top()
    };
    assert_eq!(button(&mut plain) - button(&mut below), px(36.));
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

const RUNS: Duration = Duration::from_secs(5);

/// A turn that runs, after enough others to scroll.
fn running(rows: impl IntoIterator<Item = Row>) -> Feed {
    let mut all = turns(1..9);
    all.push(prompt(18, 9, "Do it."));
    all.extend(rows);
    working(feed(all), 9, RUNS)
}

fn row_name(name: fn(&str) -> Name, at: i64) -> Name {
    name(&format!("row-{at}"))
}

#[test]
fn a_call_opens_and_closes_where_it_is() {
    let output = "A line of the output.\n".repeat(60);
    let mut chat = Chat::open(DESKTOP, running([shell(19, 9, "ls -l", &output)]));
    let own = row_name(names::call, 19);
    let (toggle, details) = (names::toggle(&own), names::details(&own));
    let before = chat.place(&toggle);
    assert_eq!(before.size.height, px(30.));
    // Its icon is in line with the text of the messages.
    assert_eq!(chat.place(&own).left(), px(48. - 13.));
    let heard = chat.driver.heard(&toggle).expect("a button");
    assert_eq!(heard.label.as_deref(), Some("Shell ls -l"));
    assert!(!chat.has(&details));
    chat.driver.click(&toggle);
    chat.settle();
    assert_eq!(chat.place(&toggle), before);
    assert_eq!(chat.place(&details).size.height, px(400.));
    chat.driver.click(&toggle);
    chat.settle();
    assert!(!chat.has(&details));
}

#[test]
fn the_chat_stays_while_the_details_of_a_call_scroll() {
    let output = "A line of the output.\n".repeat(30);
    let mut chat = Chat::open(DESKTOP, running([shell(19, 9, "ls", &output)]));
    let own = row_name(names::call, 19);
    let (toggle, details) = (names::toggle(&own), names::details(&own));
    chat.driver.click(&toggle);
    chat.settle();
    chat.scroll(-250.);
    let place = chat.place(&toggle);
    let y = f32::from(chat.place(&details).top()) + 100.;
    chat.scroll_at(y, -100.);
    assert_eq!(chat.place(&toggle), place, "only the details scrolled");
    chat.scroll_at(y, 2000.);
    assert_eq!(chat.place(&toggle), place, "they went back to their start");
    chat.scroll_at(y, 100.);
    assert_eq!(chat.place(&toggle).top(), place.top() + px(100.));
}

#[test]
fn calls_in_a_row_are_one_line() {
    let calls = [
        thought(19, 9, "Hm."),
        shell(20, 9, "ls", "a"),
        shell(21, 9, "cat a", "b"),
    ];
    let mut chat = Chat::open(DESKTOP, running(calls.clone()));
    let own = row_name(names::group, 19);
    let toggle = names::toggle(&own);
    let heard = chat.driver.heard(&toggle).expect("a button");
    assert_eq!(heard.label.as_deref(), Some("Ran 2 commands"));
    let inner = row_name(names::call, 20);
    assert!(!chat.has(&inner));
    chat.driver.click(&toggle);
    chat.settle();
    assert_eq!(chat.place(&inner).size.height, px(32.));
    let between = chat.place(&row_name(names::call, 21)).top() - chat.place(&inner).top();
    assert_eq!(between, px(32.), "there is no space between them");
    chat.driver.click(&names::toggle(&inner));
    chat.settle();
    assert!(chat.has(&names::details(&inner)));
}

#[test]
fn an_open_call_stays_open_when_it_becomes_a_group() {
    let first = shell(19, 9, "ls", "a");
    let mut chat = Chat::open(DESKTOP, running([first.clone()]));
    let call = row_name(names::call, 19);
    chat.driver.click(&names::toggle(&call));
    chat.settle();
    chat.show(running([first, shell(20, 9, "pwd", "b")]));
    assert!(chat.has(&row_name(names::group, 19)));
    assert!(chat.has(&names::details(&call)));
}

fn done(calls: [Row; 2]) -> Feed {
    let mut rows = turns(1..2);
    rows.push(prompt(4, 2, "Do it."));
    rows.extend(calls);
    rows.push(reply(7, 2, "Done."));
    feed(rows)
}

#[test]
fn a_turn_folds_when_it_is_over() {
    let calls = [shell(5, 2, "ls", "a"), read(6, 2, "/a/b.rs", "x")];
    let mut chat = Chat::open(DESKTOP, done(calls));
    let line = names::turn("row-4");
    assert!(!chat.has(&row_name(names::call, 5)));
    chat.driver.click(&names::toggle(&line));
    chat.settle();
    assert!(chat.has(&row_name(names::call, 5)));
    chat.driver.click(&names::toggle(&line));
    chat.settle();
    assert!(!chat.has(&row_name(names::call, 5)));
}

#[test]
fn a_turn_that_somebody_looks_into_does_not_fold() {
    let calls = [shell(5, 2, "ls", "a"), read(6, 2, "/a/b.rs", "x")];
    let over = done(calls);
    let mut chat = Chat::open(DESKTOP, working(over.clone(), 2, RUNS));
    let group = row_name(names::group, 5);
    chat.driver.click(&names::toggle(&group));
    chat.settle();
    chat.show(over);
    assert!(chat.has(&group));
    assert!(chat.has(&row_name(names::call, 6)));
}

#[test]
fn the_mouse_offers_the_file_of_a_call() {
    let mut chat = Chat::open(DESKTOP, running([read(19, 9, "/a/b.rs", "x")]));
    let own = row_name(names::call, 19);
    let button = names::open_file(&own);
    assert!(!chat.has(&button));
    chat.driver.hover(&names::toggle(&own));
    chat.settle();
    chat.driver.click(&button);
    assert_eq!(*chat.files.borrow(), ["/a/b.rs"]);
    assert!(!chat.has(&names::details(&own)), "it did not open");
}

#[test]
fn a_call_without_details_does_not_open() {
    let detail = json!({ "type": "sub_agent", "log": "" });
    let quiet = call(19, 9, "Task", ToolStatus::Running, detail);
    let mut chat = Chat::open(DESKTOP, running([quiet]));
    let own = row_name(names::call, 19);
    assert!(chat.has(&own));
    let heard = chat.driver.heard(&names::toggle(&own));
    assert!(heard.is_none_or(|heard| heard.label.is_none()));
}

#[test]
fn what_an_agent_says_aloud_is_a_message() {
    let detail = json!({ "type": "unknown", "input": "Hello.", "output": null });
    let said = call(19, 9, "speak", ToolStatus::Completed, detail);
    let mut chat = Chat::open(DESKTOP, running([said]));
    assert!(chat.has(&row_name(names::spoken, 19)));
}

#[test]
fn notes_stand_between_the_messages() {
    let mut chat = Chat::open(DESKTOP, running(notes(19, 9)));
    let tasks = row_name(names::tasks, 19);
    for name in [
        tasks.clone(),
        row_name(names::notice, 20),
        row_name(names::notice, 22),
        row_name(names::compaction, 23),
        row_name(names::switch, 25),
    ] {
        assert!(chat.has(&name), "there is no {}", name.as_str());
    }
    assert_eq!(
        chat.place(&row_name(names::notice, 20)).size.height,
        px(40.)
    );
    let details = row_name(names::switch_details, 25);
    assert!(!chat.has(&details));
    chat.driver.click(&row_name(names::switch_toggle, 25));
    chat.settle();
    assert!(chat.has(&details));
}
