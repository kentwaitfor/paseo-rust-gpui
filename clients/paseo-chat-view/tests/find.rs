//! Looking for a text in a chat, without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Bounds, Entity, Pixels, PlatformInput, ScrollDelta, ScrollEvent, Size, point, px, size,
};
use paseo_chat::find::{Hit, Page, Role, Run};
use paseo_chat_view::{ChatEvent, ChatView, Feed, names};
use paseo_client::chats::Load;
use paseo_ui::driver::Driver;
use paseo_ui::find_bar::Names;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use sample::{album, at, change, feed, prompt, reply, shell, turns};

const DESKTOP: Size<Pixels> = size(px(900.), px(700.));
const FRAME: Duration = Duration::from_millis(16);
/// Between the bar and the match, and around the letters of a line.
const BELOW: std::ops::Range<f32> = 7.0..13.0;

/// The query, and where the page starts.
type Asked = (Run, String, Option<i64>);

struct Seeker {
    driver: Driver,
    view: Entity<ChatView>,
    asked: Rc<RefCell<Vec<Asked>>>,
    jumps: Rc<RefCell<Vec<i64>>>,
}

impl Seeker {
    fn open(feed: Feed) -> Self {
        let asked = Rc::<RefCell<Vec<_>>>::default();
        let jumps = Rc::<RefCell<Vec<_>>>::default();
        let mut entity = None;
        let driver = Driver::open(DESKTOP, Preference::Auto, |_, cx| {
            let view = ChatView::new(feed, album(cx), |_| at(100_000), cx);
            let (asked, jumps) = (asked.clone(), jumps.clone());
            cx.subscribe_self(move |_, event, _| match event {
                ChatEvent::Search { run, query, cursor } => {
                    asked.borrow_mut().push((*run, query.clone(), *cursor));
                }
                ChatEvent::Jump(place) => jumps.borrow_mut().push(place.seq),
                _ => {}
            })
            .detach();
            entity = Some(cx.entity());
            view
        });
        let view = entity.expect("it was opened");
        let mut seeker = Self {
            driver,
            view,
            asked,
            jumps,
        };
        seeker.settle();
        seeker.find();
        seeker
    }

    fn find(&mut self) {
        let view = self.view.clone();
        self.driver
            .update(|window, cx| view.update(cx, |view, cx| view.find(window, cx)));
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..6 {
            self.driver.wait(FRAME);
        }
    }

    fn show(&mut self, feed: Feed) {
        self.driver
            .update(|_, cx| self.view.update(cx, |view, cx| view.show(feed, cx)));
        self.settle();
    }

    /// Writes something, and waits until the daemon is asked.
    fn looks_for(&mut self, text: &str) -> Run {
        self.driver.type_text(text);
        self.driver.wait(Duration::from_millis(130));
        let mut asked = self.asked.take();
        let (run, query, cursor) = asked.pop().expect("the daemon was asked");
        assert!(asked.is_empty(), "only once");
        assert_eq!((query.as_str(), cursor), (text, None));
        run
    }

    /// The daemon finds the text in the messages with these numbers.
    fn found(&mut self, run: Run, hits: &[(i64, Role)]) {
        let hits = hits.iter().map(|&(seq, role)| Hit {
            seq,
            role,
            count: 1,
        });
        let page = Page {
            epoch: "epoch".into(),
            hits: hits.collect(),
            next: None,
        };
        self.answers(run, Some(page));
    }

    fn answers(&mut self, run: Run, page: Option<Page>) {
        self.driver.update(|_, cx| {
            self.view.update(cx, |view, cx| view.found(run, page, cx));
        });
        self.settle();
    }

    fn says(&mut self) -> String {
        let heard = self.driver.heard(&Names::found(&names::FIND));
        heard.expect("the bar is there").value.unwrap_or_default()
    }

    #[track_caller]
    fn place(&mut self, name: &Name) -> Bounds<Pixels> {
        let place = self.driver.find(name);
        place.unwrap_or_else(|| panic!("there is no {}", name.as_str()))
    }

    /// How far the first line of a reply is below the bar.
    #[track_caller]
    fn below_bar(&mut self, row: i64) -> f32 {
        let bar = self.place(&names::FIND).bottom();
        let reply = self.place(&names::reply(&format!("row-{row}")));
        (reply.top() + px(12.) - bar).into()
    }
}

#[test]
fn it_goes_to_an_old_message_and_through_its_matches() {
    let mut seeker = Seeker::open(feed(turns(1..60)));
    let run = seeker.looks_for("answer 12,");
    assert_eq!(seeker.says(), "Searching…");
    seeker.found(run, &[(25, Role::Assistant)]);
    assert_eq!(seeker.says(), "1 of 6");
    let first = seeker.below_bar(25);
    assert!(BELOW.contains(&(first + 2.5)), "{first}");

    // The last one is some lines below, which is where it is now.
    seeker.driver.press("shift-enter");
    seeker.settle();
    assert_eq!(seeker.says(), "6 of 6");
    assert!(seeker.below_bar(25) < first - 20.);
    seeker.driver.press("enter");
    seeker.settle();
    assert_eq!(seeker.says(), "1 of 6");
    assert_eq!(seeker.below_bar(25), first);
}

#[test]
fn it_stays_where_the_user_scrolls_to() {
    let mut seeker = Seeker::open(feed(turns(1..60)));
    let run = seeker.looks_for("answer 12,");
    seeker.found(run, &[(25, Role::Assistant)]);
    let before = seeker.below_bar(25);
    seeker.driver.update(|window, cx| {
        let event = ScrollEvent {
            position: point(px(200.), px(400.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(50.))),
            ..ScrollEvent::default()
        };
        window.dispatch_event(PlatformInput::Scroll(event), cx);
    });
    seeker.settle();
    assert_eq!(seeker.below_bar(25), before + 50.);
    assert_eq!(seeker.says(), "1 of 6");
}

#[test]
fn a_message_that_is_not_there_yet_is_loaded() {
    let some = change(&feed(turns(20..30)), |open| open.has_older = true);
    let mut seeker = Seeker::open(some.clone());
    let run = seeker.looks_for("question 3");
    seeker.found(run, &[(6, Role::User)]);
    assert_eq!(seeker.jumps.take(), [6]);
    assert_eq!(seeker.says(), "Loading…");
    seeker.show(change(&some, |open| open.jump = Load::Loading));
    assert_eq!(seeker.says(), "Loading…");
    let whole = change(&feed(turns(1..30)), |open| open.ended_jumps = 1);
    seeker.show(whole);
    seeker.settle();
    assert_eq!(seeker.says(), "1 of 1");
    let bar = seeker.place(&names::FIND);
    let question = seeker.place(&names::prompt("row-6"));
    let below = f32::from(question.top() + px(16.) - bar.bottom());
    assert!(BELOW.contains(&(below + 2.5)), "{below}");
}

#[test]
fn a_folded_turn_opens_for_its_match() {
    let mut rows = vec![
        prompt(1, 1, "Do it"),
        reply(2, 1, "First the needle"),
        shell(3, 1, "ls", "nothing"),
        shell(4, 1, "ls -a", "nothing"),
        reply(5, 1, "It is done"),
    ];
    rows.extend(turns(3..6));
    let mut seeker = Seeker::open(feed(rows));
    let hidden = names::reply("row-2");
    let is_folded = seeker.driver.find(&hidden).is_none();
    let run = seeker.looks_for("needle");
    seeker.found(run, &[(2, Role::Assistant)]);
    assert_eq!(seeker.says(), "1 of 1");
    assert!(is_folded, "otherwise this shows nothing");
    seeker.place(&hidden);
}

#[test]
fn a_very_long_message_shows_everything_for_its_match() {
    let long = format!("{}\n\nneedle", "word ".repeat(7000));
    let rows = vec![prompt(1, 1, "Write"), reply(2, 1, &long)];
    let mut seeker = Seeker::open(feed(rows));
    let capped = names::capped("row-2");
    assert!(seeker.driver.find(&capped).is_some());
    let run = seeker.looks_for("needle");
    seeker.found(run, &[(2, Role::Assistant)]);
    assert_eq!(seeker.says(), "1 of 1");
    assert!(seeker.driver.find(&capped).is_none());
    seeker.driver.press("escape");
    seeker.settle();
    assert!(seeker.driver.find(&names::FIND).is_none());
    assert!(seeker.driver.find(&capped).is_some());
}

#[test]
fn a_failed_search_says_why_and_can_be_tried_again() {
    let mut seeker = Seeker::open(feed(turns(1..3)));
    let run = seeker.looks_for("answer");
    seeker.answers(run, None);
    assert_eq!(seeker.says(), "Failed");
    seeker.place(&names::FIND_FAILURE);
    seeker.driver.click(&names::FIND_RETRY);
    seeker.driver.wait(Duration::from_millis(130));
    assert!(seeker.driver.find(&names::FIND_FAILURE).is_none());
    let (run, _, _) = seeker.asked.take().pop().expect("it was asked again");
    seeker.found(run, &[]);
    assert_eq!(seeker.says(), "No matches");
}

#[test]
fn closing_keeps_the_text_for_the_next_time() {
    let mut seeker = Seeker::open(feed(turns(1..3)));
    let run = seeker.looks_for("answer");
    seeker.driver.press("escape");
    seeker.settle();
    assert!(seeker.driver.find(&names::FIND).is_none());
    // Nobody waits for this any more.
    seeker.found(run, &[(3, Role::Assistant)]);
    seeker.find();
    seeker.driver.wait(Duration::from_millis(130));
    let (_, query, _) = seeker.asked.take().pop().expect("it was asked again");
    assert_eq!(query, "answer");
    // What is written now replaces it.
    seeker.looks_for("q");
}

/// From a browser test of the original, `chat-find.spec.ts`.
#[test]
fn keys_move_the_chat_after_the_bar_closed() {
    let mut seeker = Seeker::open(feed(turns(1..60)));
    let run = seeker.looks_for("answer 12,");
    seeker.found(run, &[(25, Role::Assistant)]);
    let mut close = |act: &dyn Fn(&mut Driver)| {
        act(&mut seeker.driver);
        seeker.settle();
        assert!(seeker.driver.find(&names::FIND).is_none());
        let row = names::reply("row-25");
        let before = seeker.place(&row).top();
        seeker.driver.press("pageup");
        seeker.settle();
        let above = seeker.place(&row).top();
        assert!(above > before + px(100.));
        seeker.driver.press("pagedown");
        seeker.settle();
        let below = seeker.driver.find(&row).map(|row| row.top());
        assert!(below.is_none_or(|below| below < above - px(100.)));
        seeker.find();
        seeker.driver.wait(Duration::from_millis(130));
        let (run, _, _) = seeker.asked.take().pop().expect("it was asked again");
        seeker.found(run, &[(25, Role::Assistant)]);
    };
    close(&|driver| driver.press("escape"));
    close(&|driver| driver.click(&Names::close(&names::FIND)));
}
