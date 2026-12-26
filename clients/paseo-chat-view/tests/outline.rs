//! The outline beside a chat, without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Bounds, Entity, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, Size, point, px, size,
};
use paseo_chat::outline::{Prompt, Prompts};
use paseo_chat_view::{ChatEvent, ChatView, Feed, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use sample::{album, at, change, feed, prompt, reply, turns};

const DESKTOP: Size<Pixels> = size(px(1100.), px(700.));
const FRAME: Duration = Duration::from_millis(16);
/// Before a mouse that rests gets something.
const REST: Duration = Duration::from_millis(170);
/// Until the list goes without a mouse, or is where it should be.
const LONG: Duration = Duration::from_millis(900);
const AWAY: Point<Pixels> = point(px(700.), px(600.));

struct Reader {
    driver: Driver,
    view: Entity<ChatView>,
    questions: Rc<RefCell<Vec<u64>>>,
    jumps: Rc<RefCell<Vec<i64>>>,
}

fn with_outline(mut feed: Feed) -> Feed {
    feed.has_outline = true;
    feed
}

impl Reader {
    fn open_at(size: Size<Pixels>, feed: Feed) -> Self {
        let questions = Rc::<RefCell<Vec<_>>>::default();
        let jumps = Rc::<RefCell<Vec<_>>>::default();
        let mut entity = None;
        let driver = Driver::open(size, Preference::Auto, |_, cx| {
            let view = ChatView::new(with_outline(feed), album(cx), |_| at(100_000), cx);
            let (questions, jumps) = (questions.clone(), jumps.clone());
            cx.subscribe_self(move |_, event, _| match event {
                ChatEvent::ListPrompts(question) => questions.borrow_mut().push(*question),
                ChatEvent::Jump(place) => jumps.borrow_mut().push(place.seq),
                _ => {}
            })
            .detach();
            entity = Some(cx.entity());
            view
        });
        let mut reader = Self {
            driver,
            view: entity.expect("it was opened"),
            questions,
            jumps,
        };
        reader.settle();
        reader
    }

    /// A chat with so many prompts, which all are loaded.
    fn open(prompts: i64) -> Self {
        let mut reader = Self::open_at(DESKTOP, feed(turns(1..prompts + 1)));
        reader.knows(prompts);
        reader
    }

    fn settle(&mut self) {
        for _ in 0..6 {
            self.driver.wait(FRAME);
        }
    }

    fn knows(&mut self, prompts: i64) {
        let question = self.questions.take().pop().expect("it was asked");
        self.answers(question, "epoch", prompts);
    }

    fn answers(&mut self, question: u64, epoch: &str, prompts: i64) {
        let prompts = (1..=prompts).map(|turn| Prompt {
            seq: turn * 2,
            preview: format!("Question {turn}").into(),
        });
        let prompts = Prompts {
            epoch: epoch.into(),
            prompts: prompts.collect(),
        };
        self.driver.update(|_, cx| {
            self.view
                .update(cx, |view, cx| view.listed(question, Some(prompts), cx));
        });
        self.settle();
    }

    fn show(&mut self, feed: Feed) {
        self.driver.update(|_, cx| {
            self.view
                .update(cx, |view, cx| view.show(with_outline(feed), cx));
        });
        self.settle();
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    #[track_caller]
    fn place(&mut self, name: &Name) -> Bounds<Pixels> {
        let place = self.driver.find(name);
        place.unwrap_or_else(|| panic!("there is no {}", name.as_str()))
    }

    #[track_caller]
    fn point_at(&mut self, name: &Name, then: Duration) {
        let place = self.place(name).center();
        self.driver.move_mouse(place);
        self.driver.wait(then);
        self.settle();
    }

    /// How far a prompt is below the top of the chat.
    #[track_caller]
    fn below_top(&mut self, turn: i64) -> Pixels {
        let top = self.place(&names::CHAT).top();
        self.place(&names::prompt(&format!("row-{}", turn * 2)))
            .top()
            - top
    }

    /// What the tab key does in the app.
    fn tab(&mut self) {
        self.driver.press("tab");
        self.driver.update(|window, cx| window.focus_next(cx));
        self.settle();
    }

    fn scroll(&mut self, by: f32) {
        self.driver.update(|window, cx| {
            let event = ScrollEvent {
                position: window.mouse_position(),
                delta: ScrollDelta::Pixels(point(px(0.), px(by))),
                ..ScrollEvent::default()
            };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        });
        self.settle();
    }
}

#[test]
fn a_tick_shows_its_prompt_and_goes_there() {
    let mut reader = Reader::open(10);
    let tick = names::outline_tick(6);
    let is_current = |reader: &mut Reader, seq| {
        let heard = reader.driver.heard(&names::outline_tick(seq));
        heard.expect("a tick").is_selected
    };
    assert!(!is_current(&mut reader, 6), "it is near its end");
    reader.point_at(&tick, Duration::ZERO);
    assert!(!reader.is_there(&names::OUTLINE_PREVIEW), "too early");
    reader.driver.wait(REST);
    reader.settle();
    let (preview, place) = (reader.place(&names::OUTLINE_PREVIEW), reader.place(&tick));
    assert_eq!(preview.size, size(px(260.), px(48.)));
    assert_eq!(preview.left() - place.right(), px(4.));
    assert_eq!(preview.center().y, place.center().y);

    reader.driver.click(&tick);
    reader.settle();
    assert_eq!(reader.below_top(3), px(8.));
    assert!(is_current(&mut reader, 6));
    reader.driver.move_mouse(AWAY);
    reader.settle();
    assert!(!reader.is_there(&names::OUTLINE_PREVIEW));
}

#[test]
fn the_preview_goes_with_the_chat() {
    let mut reader = Reader::open(10);
    reader.point_at(&names::outline_tick(6), REST);
    assert!(reader.is_there(&names::OUTLINE_PREVIEW));
    reader
        .driver
        .update(|_, cx| reader.view.update(cx, ChatView::hide));
    reader.settle();
    assert!(!reader.is_there(&names::OUTLINE_PREVIEW));
}

#[test]
fn a_chat_without_room_or_without_a_choice_has_no_outline() {
    let mut reader = Reader::open(1);
    assert!(!reader.is_there(&names::OUTLINE));
    reader.show(feed(turns(1..3)));
    reader.knows(2);
    assert!(reader.is_there(&names::OUTLINE));
    reader.driver.resize(size(px(917.), px(700.)));
    reader.settle();
    assert!(!reader.is_there(&names::OUTLINE));
    reader.driver.resize(size(px(918.), px(700.)));
    reader.settle();
    assert!(reader.is_there(&names::OUTLINE));
}

#[test]
fn a_long_chat_lists_its_prompts() {
    let mut reader = Reader::open(150);
    let rail = reader.place(&names::OUTLINE);
    assert_eq!(rail.size, size(px(36.), px(192.)));
    reader.point_at(&names::outline_ticks(5), REST);
    let list = reader.place(&names::OUTLINE_LIST);
    assert_eq!(list.size, size(px(320.), px(316.)));
    assert_eq!(list.left() - rail.right(), px(4.));
    let first_line = list.top() + px(5.);
    assert_eq!(reader.place(&names::outline_row(60)).top(), first_line);

    // The list follows the mouse along the ticks.
    reader.point_at(&names::outline_ticks(23), LONG);
    let last = reader.place(&names::outline_row(300));
    assert!(last.bottom() <= list.bottom());
    assert!(
        !reader.is_there(&names::outline_row(60)),
        "only some are drawn"
    );

    // On the way back it is stopped by the mouse that comes for one of its lines.
    reader.point_at(&names::outline_ticks(12), LONG);
    reader.point_at(&names::outline_row(160), LONG);
    reader.scroll(-28. * 3.);
    let before = reader.place(&names::outline_row(160)).top();
    reader.settle();
    assert_eq!(reader.place(&names::outline_row(160)).top(), before);
    reader.driver.click(&names::outline_row(162));
    reader.settle();
    assert!(!reader.is_there(&names::OUTLINE_LIST));
    assert_eq!(reader.below_top(81), px(8.));
}

#[test]
fn a_press_on_a_tick_goes_to_the_middle_of_its_prompts() {
    let mut reader = Reader::open(150);
    reader.driver.click(&names::outline_ticks(5));
    reader.settle();
    assert_eq!(reader.below_top(34), px(8.));
    assert!(!reader.is_there(&names::OUTLINE_LIST));
}

#[test]
fn the_list_goes_when_nobody_wants_it() {
    let mut reader = Reader::open(150);
    let tick = names::outline_ticks(5);
    reader.point_at(&tick, REST);
    reader.driver.press("escape");
    reader.settle();
    assert!(!reader.is_there(&names::OUTLINE_LIST));

    reader.driver.move_mouse(AWAY);
    reader.point_at(&tick, REST);
    assert!(reader.is_there(&names::OUTLINE_LIST));
    reader.driver.move_mouse(AWAY);
    reader.settle();
    assert!(reader.is_there(&names::OUTLINE_LIST), "it can come back");
    reader.point_at(&tick, LONG);
    assert!(reader.is_there(&names::OUTLINE_LIST));
    reader.driver.move_mouse(AWAY);
    reader.driver.wait(REST);
    reader.settle();
    assert!(!reader.is_there(&names::OUTLINE_LIST));

    reader.point_at(&tick, REST);
    reader.driver.click_at(AWAY);
    reader.settle();
    assert!(!reader.is_there(&names::OUTLINE_LIST));
}

#[test]
fn a_mouse_that_crosses_the_ticks_opens_nothing() {
    let mut reader = Reader::open(150);
    let place = reader.place(&names::outline_ticks(5));
    for step in 0..8 {
        let at = point(place.left() + px(4.) + px(4.5) * step, place.center().y);
        reader.driver.move_mouse(at);
        reader.driver.wait(Duration::from_millis(100));
    }
    assert!(!reader.is_there(&names::OUTLINE_LIST));
}

#[test]
fn the_wheel_over_the_ticks_moves_the_list() {
    let mut reader = Reader::open(150);
    reader.point_at(&names::outline_ticks(5), REST);
    let before = reader.place(&names::outline_row(66)).top();
    reader.scroll(-56.);
    assert_eq!(
        reader.place(&names::outline_row(66)).top(),
        before - px(56.)
    );
    // The next tick leads it again.
    reader.point_at(&names::outline_ticks(0), LONG);
    assert!(reader.is_there(&names::outline_row(2)));
}

#[test]
fn the_keyboard_gets_the_list_too() {
    let mut reader = Reader::open(150);
    let first = names::outline_ticks(0);
    for _ in 0..40 {
        if reader.driver.has_focus(&first) {
            break;
        }
        reader.tab();
    }
    reader.settle();
    assert!(reader.driver.has_focus(&first), "it can be reached");
    assert!(reader.is_there(&names::OUTLINE_LIST));
    reader.tab();
    reader.driver.press("enter");
    reader.settle();
    assert!(!reader.is_there(&names::OUTLINE_LIST));
    assert_eq!(reader.below_top(9), px(8.));
}

#[test]
fn it_asks_again_only_for_a_new_prompt() {
    let few = feed(turns(1..5));
    let mut reader = Reader::open_at(DESKTOP, few.clone());
    assert_eq!(reader.questions.take(), [1]);
    reader.show(change(&few, |open| open.has_older = true));
    assert_eq!(reader.questions.take(), [0; 0]);
    let mut rows = turns(1..5);
    rows.push(prompt(10, 5, "Question 5"));
    reader.show(feed(rows));
    assert_eq!(reader.questions.take(), [2]);

    // An answer that comes late, and one about a chat that was replaced, are of no use.
    reader.answers(1, "epoch", 4);
    reader.answers(2, "another", 5);
    assert!(!reader.is_there(&names::OUTLINE));
    reader.answers(2, "epoch", 5);
    assert!(reader.is_there(&names::outline_tick(10)));

    let not_synced = change(&few, |open| open.is_synced = false);
    reader.show(not_synced);
    assert_eq!(reader.questions.take(), [0; 0]);
}

#[test]
fn a_prompt_that_is_not_there_yet_is_loaded() {
    let some = change(&feed(turns(20..30)), |open| open.has_older = true);
    let mut reader = Reader::open_at(DESKTOP, some);
    reader.knows(24);
    reader.driver.click(&names::outline_tick(6));
    assert_eq!(reader.jumps.take(), [6]);
    reader.show(change(&feed(turns(1..30)), |open| open.ended_jumps = 1));
    reader.settle();
    assert_eq!(reader.below_top(3), px(8.));
}

/// From a browser test of the original, `chat-outline.spec.ts`.
#[test]
fn the_newest_prompt_is_the_current_one_while_its_answer_grows() {
    let mut reader = Reader::open(10);
    let newest = names::outline_tick(20);
    reader.driver.click(&newest);
    reader.settle();
    // There is not enough below it to have it at the top.
    let chat = reader.place(&names::CHAT);
    let place = reader.place(&names::prompt("row-20"));
    assert!(place.top() > chat.top() + px(8.) && place.bottom() < chat.bottom());

    let mut rows = turns(1..10);
    rows.push(prompt(20, 10, "Question 10"));
    for paragraphs in [1, 20, 200] {
        let mut grown = rows.clone();
        grown.push(reply(21, 10, &"One more paragraph.\n\n".repeat(paragraphs)));
        reader.show(feed(grown));
        reader.settle();
    }
    assert!(!reader.is_there(&names::prompt("row-20")), "it is above");
    let heard = reader.driver.heard(&newest).expect("a tick");
    assert!(heard.is_selected);
}
