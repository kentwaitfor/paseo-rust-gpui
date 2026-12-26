//! The chat, used without a window.

#[path = "view/commands.rs"]
mod commands;
#[path = "view/diagrams.rs"]
mod diagrams;
#[path = "view/groups.rs"]
mod groups;
#[path = "view/paging.rs"]
mod paging;
#[path = "view/plans.rs"]
mod plans;
mod sample;
#[path = "view/senders.rs"]
mod senders;
#[path = "view/thoughts.rs"]
mod thoughts;
#[path = "view/turn_end.rs"]
mod turn_end;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Bounds, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, Size, point, px, size,
};
use paseo_attachments_view::names as attachments;
use paseo_chat_view::{ChatEvent, ChatView, Feed, ForkWish, Forks, Known, TurnEnd, names};
use paseo_client::Failure;
use paseo_client::chat::{Content, Row, ToolStatus};
use paseo_client::chats::Load;
use paseo_client::creation::Boundary;
use paseo_content::links::{Lead, Origin};
use paseo_protocol::AgentRewindMode;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::storage::storage;
use paseo_ui::theme::Preference;
use sample::{
    album, at, attached, call, change, feed, file, notes, own_picture, prompt, read, reply, shell,
    thought, turns, working,
};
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
    ends: Rc<Cell<usize>>,
}

impl Chat {
    fn open(size: Size<Pixels>, feed: Feed) -> Self {
        Self::open_as(size, feed, |view| view)
    }

    fn open_as(size: Size<Pixels>, feed: Feed, made: fn(ChatView) -> ChatView) -> Self {
        let asked = Rc::new(Cell::new(0));
        let files = Rc::<RefCell<Vec<String>>>::default();
        let ends = Rc::new(Cell::new(0));
        let mut entity = None;
        let mut driver = Driver::open(size, Preference::Auto, |_, cx| {
            let view = made(ChatView::new(feed, album(cx), |_| at(100_000), cx));
            let (asked, wanted) = (asked.clone(), files.clone());
            let ends = ends.clone();
            cx.subscribe_self(move |_, event, _| match event {
                ChatEvent::LoadOlder => asked.set(asked.get() + 1),
                ChatEvent::LoadEnd => ends.set(ends.get() + 1),
                ChatEvent::OpenFile(file) => {
                    let line = file.lines.start.map(|line| format!(":{line}"));
                    let line = line.unwrap_or_default();
                    wanted.borrow_mut().push(format!("{}{line}", file.path));
                }
                ChatEvent::OpenFound(file) => {
                    wanted.borrow_mut().push(format!("find {}", file.ending));
                }
                ChatEvent::LookUp(file) => {
                    wanted.borrow_mut().push(format!("look up {}", file.ending));
                }
                ChatEvent::OpenAgent(sender) => wanted.borrow_mut().push(sender.id.clone()),
                ChatEvent::WriteCommand(command) => {
                    wanted.borrow_mut().push(format!("write {command}"));
                }
                ChatEvent::OpenPage(url) => wanted.borrow_mut().push(url.clone()),
                ChatEvent::LinkMenu { url, .. } => {
                    wanted.borrow_mut().push(format!("a menu for {url}"));
                }
                ChatEvent::Enlarge(_) => wanted.borrow_mut().push("a picture".into()),
                ChatEvent::Answer { .. }
                | ChatEvent::Search { .. }
                | ChatEvent::ListPrompts(_)
                | ChatEvent::Jump(_) => {}
                ChatEvent::Rewind { message, mode, .. } => {
                    wanted.borrow_mut().push(format!("{mode:?} {message}"));
                }
                ChatEvent::Fork(ForkWish {
                    turn,
                    boundary,
                    target,
                }) => {
                    let place = match boundary {
                        Boundary::Now => "now".into(),
                        Boundary::Row(at) => format!("row {}", at.seq),
                        Boundary::Message(id) => id.clone(),
                    };
                    let wish = format!("{turn:?} at {place} in a {target:?}");
                    wanted.borrow_mut().push(wish);
                }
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
            ends,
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
fn the_newest_messages_are_loaded_before_it_goes_to_the_end() {
    let behind = change(&feed(turns(1..9)), |open| open.has_newer = true);
    let mut chat = Chat::open(DESKTOP, behind.clone());
    chat.scroll(400.);
    let before = chat.place(&question(6));
    chat.driver.click(&names::TO_END);
    chat.settle();
    assert_eq!(chat.ends.get(), 1);
    assert_eq!(chat.place(&question(6)), before, "it waits");

    chat.show(change(&behind, |open| {
        open.newest = Load::Failed(Failure::TimedOut("Too late".into()));
        open.ended_returns = 1;
    }));
    assert_eq!(chat.place(&question(6)), before);
    chat.driver.click(&names::TO_END);
    assert_eq!(chat.ends.get(), 2);
    let whole = feed(turns(1..12));
    chat.show(change(&whole, |open| open.ended_returns = 2));
    assert!(chat.place(&answer(11)).bottom() < px(700.));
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
    let mut chat = Chat::open_as(DESKTOP, feed(turns(1..9)), ChatView::below_a_bar);
    chat.scroll(400.);
    let before = chat.place(&question(6));
    chat.show(feed(turns(1..10)));
    assert_eq!(chat.place(&question(6)), before);

    let button = chat.place(&names::TO_END);
    assert_eq!(
        button,
        Bounds::new(point(px(426.), px(600.)), size(px(48.), px(48.)))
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
fn a_turn_tells_what_the_provider_counted() {
    let stats = |turn| names::turn_stats(turn);
    let mut rows = turns(1..3);
    rows[1].metrics = serde_json::from_value(json!([
        { "label": "Tokens", "value": "1,234" },
        { "label": "Cache", "value": "91%", "tone": "ok" },
    ]))
    .expect("metrics");
    let mut chat = Chat::open(DESKTOP, feed(rows));
    let heard = chat.driver.heard(&stats("row-3")).expect("a button");
    assert_eq!(heard.label.as_deref(), Some("Turn stats"));
    assert!(!chat.has(&stats("row-5")));

    let button = chat.place(&stats("row-3"));
    let fork = chat.place(&names::fork("row-3"));
    assert_eq!(button.size, fork.size);
    assert_eq!(button.left() - fork.right(), px(8.));
    chat.driver.hover(&stats("row-3"));
    let details = chat.place(&names::TURN_STATS);
    assert_eq!(details.left(), button.left());
    assert_eq!(button.top() - details.bottom(), px(8.));
    assert_eq!(details.size.width, px(220.));
}

#[test]
fn the_agent_goes_back_to_an_earlier_message() {
    let button = names::rewind("row-2");
    let mut own = feed(turns(1..3));
    let mut chat = Chat::open(DESKTOP, own.clone());
    assert!(!chat.has(&button));

    own.rewinds = Rc::from([AgentRewindMode::Conversation, AgentRewindMode::Both]);
    chat.show(own);
    // Between the time and the button that copies.
    let place = chat.place(&button);
    assert_eq!(place.size, size(px(24.), px(24.)));
    let time = chat.place(&names::prompt_time("row-2"));
    let copy = chat.place(&names::copy_prompt("row-2"));
    assert_eq!(place.left() - time.right(), px(8.));
    assert_eq!(copy.left() - place.right(), px(8.));

    chat.driver.click(&button);
    let menu = chat.place(&names::REWIND_MENU);
    // Paseo does not count the line around the menu.
    assert_eq!(
        (menu.right(), menu.top() - place.bottom()),
        (place.right() + px(2.), px(4.))
    );
    assert!(!chat.has(&names::REWIND_FILES));
    chat.driver.click(&names::REWIND_BOTH);
    assert_eq!(chat.files.take(), ["Both message-2"]);

    // It stays until the daemon is done, and nothing else can be asked for meanwhile.
    chat.driver.press("escape");
    chat.driver.click(&names::REWIND_CONVERSATION);
    chat.driver.click(&names::REWIND_BOTH);
    assert!(chat.files.take().is_empty());
    assert!(chat.has(&names::REWIND_MENU));
    let view = chat.view.clone();
    chat.driver
        .update(|window, cx| view.update(cx, |view, cx| view.rewound(window, cx)));
    chat.settle();
    assert!(!chat.has(&names::REWIND_MENU));
    chat.driver.click(&button);
    assert!(chat.has(&names::REWIND_MENU));
}

#[test]
fn a_chat_can_be_forked_after_each_turn() {
    let button = names::fork("row-3");
    let mut chat = Chat::open(DESKTOP, feed(turns(1..3)));
    // Between the button that copies and the time.
    let place = chat.place(&button);
    assert_eq!(place.size, size(px(22.), px(22.)));
    let copy = chat.place(&names::copy_turn("row-3"));
    assert_eq!(place.left() - copy.right(), px(8.));
    assert_eq!(
        chat.place(&names::turn_time("row-3")).left() - place.right(),
        px(8.)
    );

    chat.driver.click(&button);
    let menu = chat.place(&names::FORK_MENU);
    assert_eq!(
        (menu.left(), menu.top() - place.bottom()),
        (place.left(), px(4.))
    );
    chat.driver.click(&names::FORK_IN_TAB);
    assert_eq!(chat.files.take(), [r#"Row("row-3") at row 3 in a Tab"#]);

    // It stays until the new chat is there.
    chat.driver.press("escape");
    chat.driver.click(&names::FORK_IN_TAB);
    chat.driver.click(&names::FORK_IN_WORKSPACE);
    assert!(chat.files.take().is_empty());
    assert!(chat.has(&names::FORK_MENU));
    let view = chat.view.clone();
    chat.driver.update(|window, cx| {
        let turn = TurnEnd::Row("row-3".into());
        view.update(cx, |view, cx| view.forked(&turn, window, cx));
    });
    chat.settle();
    assert!(!chat.has(&names::FORK_MENU));
    chat.driver.click(&names::fork("row-5"));
    chat.driver.click(&names::FORK_IN_WORKSPACE);
    assert_eq!(
        chat.files.take(),
        [r#"Row("row-5") at row 5 in a Workspace"#]
    );
    assert!(chat.has(&names::FORK_MENU));
}

/// The daemon itself says why a turn failed, so that message has no ID from the provider.
#[test]
fn a_chat_can_be_forked_after_a_failed_turn() {
    let mut failed = reply(3, 1, "[System Error] It broke");
    let Content::Reply(said) = &mut failed.content else {
        panic!("no reply");
    };
    said.message_id = None;
    let own = feed(vec![prompt(2, 1, "Question"), failed]);
    let mut chat = Chat::open(DESKTOP, own.clone());
    chat.driver.click(&names::fork("row-3"));
    chat.driver.click(&names::FORK_IN_TAB);
    assert_eq!(chat.files.take(), [r#"Row("row-3") at row 3 in a Tab"#]);

    // An older daemon knows only IDs.
    let forks = Forks::AfterReplies;
    let mut chat = Chat::open(DESKTOP, Feed { forks, ..own });
    assert!(chat.has(&names::copy_turn("row-3")));
    assert!(!chat.has(&names::fork("row-3")));
}

#[test]
fn the_menu_goes_with_the_turn_that_ran() {
    let own = feed(turns(1..3));
    let runs = working(own.clone(), 2, Duration::ZERO);
    let mut chat = Chat::open(DESKTOP, runs.clone());
    chat.driver.click(&names::FORK_RUNNING);
    chat.driver.click(&names::FORK_IN_TAB);
    assert_eq!(chat.files.take(), ["Running at now in a Tab"]);
    chat.show(own);
    assert!(!chat.has(&names::FORK_RUNNING) && !chat.has(&names::FORK_MENU));
    chat.show(runs);
    assert!(chat.has(&names::FORK_RUNNING) && !chat.has(&names::FORK_MENU));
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

/// Selects with the mouse, and copies that.
fn select(chat: &mut Chat, from: Point<Pixels>, to: Point<Pixels>, click_count: usize) -> String {
    let button = MouseButton::Left;
    let events = [
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: from,
            click_count,
            ..MouseDownEvent::default()
        }),
        PlatformInput::MouseMove(MouseMoveEvent {
            position: to,
            pressed_button: Some(button),
            ..MouseMoveEvent::default()
        }),
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: to,
            click_count,
            ..MouseUpEvent::default()
        }),
    ];
    for event in events {
        chat.driver.update(|window, cx| {
            window.dispatch_event(event, cx);
        });
    }
    chat.driver.press("secondary-c");
    let copied = chat.driver.update(|_, cx| cx.read_from_clipboard());
    copied.and_then(|item| item.text()).unwrap_or_default()
}

#[test]
fn a_selection_goes_from_a_prompt_into_a_reply() {
    let rows = [
        prompt(2, 1, "One  two\n\n  three"),
        reply(3, 1, "Some *slanted* text"),
        prompt(4, 2, "More"),
    ];
    let mut chat = Chat::open(DESKTOP, feed(rows.into()));
    // The bubble has 16 around its text, and a line takes 21.
    let first = chat.place(&question(1));
    let line = |row: Bounds<Pixels>, at: f32| point(row.left(), row.top() + px(16. + 21. * at));
    let (start, last) = (line(first, 0.5), line(first, 2.5));
    assert_eq!(select(&mut chat, start, start, 3), "One  two\n");
    assert_eq!(select(&mut chat, last, last, 3), "  three");
    let answer = chat.place(&answer(1));
    let end = point(answer.right(), answer.center().y);
    assert_eq!(
        select(&mut chat, start, end, 1),
        "One  two\n\n  three\nSome slanted text"
    );
    assert_eq!(select(&mut chat, end, end, 3), "Some _slanted_ text");
    let more = line(chat.place(&question(2)), 0.5);
    let after = point(answer.right(), more.y);
    assert_eq!(
        select(&mut chat, end, after, 3),
        "Some slanted text\n\nMore"
    );
}

#[test]
fn what_an_agent_thought_can_be_copied() {
    let mut chat = Chat::open(DESKTOP, running([thought(19, 9, "Let me think.")]));
    let own = row_name(names::call, 19);
    chat.driver.click(&names::toggle(&own));
    chat.settle();
    let place = chat.place(&names::details(&own)).center();
    assert_eq!(select(&mut chat, place, place, 3), "Let me think.");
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

/// Pictures come one after another, so what moves has time for it.
fn arrive(chat: &mut Chat) {
    for _ in 0..60 {
        chat.driver.wait(FRAME);
    }
}

#[test]
fn a_phone_shows_calls_in_sheets() {
    let first = shell(19, 9, "ls", "a");
    let calls = [first.clone(), shell(20, 9, "pwd", "b")];
    let mut chat = Chat::open(PHONE, running(calls.clone()));
    let group = row_name(names::group, 19);
    let line = chat.place(&names::toggle(&group));
    chat.driver.click(&names::toggle(&group));
    arrive(&mut chat);
    assert_eq!(chat.place(&names::toggle(&group)), line, "it stays closed");
    // Paseo's sheet covers 60 % of the window at first.
    assert_eq!(chat.place(&names::GROUP_SHEET).top(), px(280.));
    let inner = row_name(names::call, 20);
    let place = chat.place(&inner);
    assert_eq!((place.left(), place.size.width), (px(0.), px(390.)));
    let between = place.top() - chat.place(&row_name(names::call, 19)).top();
    assert_eq!(between, px(36.));

    chat.driver.click(&names::toggle(&inner));
    arrive(&mut chat);
    assert_eq!(chat.place(&names::CALL_SHEET).top(), px(280.));
    assert!(chat.has(&names::details(&names::CALL_SHEET)));
    assert!(!chat.has(&names::details(&inner)), "nothing opens in it");
    chat.driver.click(&names::CALL_SHEET_CLOSE);
    arrive(&mut chat);
    assert!(!chat.has(&names::CALL_SHEET));
    assert!(chat.has(&names::GROUP_SHEET), "the group is still there");
    chat.driver.press("escape");
    arrive(&mut chat);
    assert!(!chat.has(&names::GROUP_SHEET));
    chat.driver.click(&names::toggle(&group));
    arrive(&mut chat);
    assert!(chat.has(&names::GROUP_SHEET), "it opens again");
}

#[test]
fn a_call_in_a_sheet_stays_as_it_was() {
    let mut chat = Chat::open(PHONE, running([shell(19, 9, "ls", "a")]));
    let own = row_name(names::call, 19);
    chat.driver.click(&names::toggle(&own));
    arrive(&mut chat);
    let details = names::details(&names::CALL_SHEET);
    let before = chat.place(&details);
    // More comes, and then the turn folds.
    let output = "A line of the output.\n".repeat(30);
    chat.show(running([shell(19, 9, "ls", &output)]));
    assert_eq!(chat.place(&details), before);
    chat.show(feed(turns(1..9)));
    assert_eq!(chat.place(&details), before);
}

#[test]
fn the_sheet_of_a_group_goes_to_its_last_call() {
    let calls = |count: i64| (0..count).map(|at| shell(19 + at, 9, "ls", "a"));
    let mut chat = Chat::open(PHONE, running(calls(20)));
    let group = row_name(names::group, 19);
    chat.driver.click(&names::toggle(&group));
    arrive(&mut chat);
    let end = chat.place(&names::GROUP_SHEET).bottom();
    assert_eq!(end, px(700.));
    let below = |chat: &mut Chat, at| end - chat.place(&row_name(names::call, at)).bottom();
    assert_eq!(below(&mut chat, 38), px(24.));
    chat.show(running(calls(21)));
    arrive(&mut chat);
    assert_eq!(below(&mut chat, 39), px(24.));
}

#[test]
fn a_group_is_a_sheet_only_while_the_window_is_narrow() {
    let calls = [shell(19, 9, "ls", "a"), shell(20, 9, "pwd", "b")];
    let mut chat = Chat::open(PHONE, running(calls));
    chat.driver
        .click(&names::toggle(&row_name(names::group, 19)));
    arrive(&mut chat);
    chat.driver.resize(DESKTOP);
    arrive(&mut chat);
    assert!(!chat.has(&names::GROUP_SHEET));
    assert!(
        chat.has(&row_name(names::call, 20)),
        "it is open in the chat"
    );
    chat.driver.resize(PHONE);
    arrive(&mut chat);
    assert!(chat.has(&names::GROUP_SHEET));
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

#[test]
fn a_growing_reply_comes_bit_by_bit_and_pushes_what_is_below() {
    let short = "One line.";
    let long = "One line.\n\nAnother one.\n\nAnd one more.\n\nAnd the last.";
    let live = |text: &str| {
        let mut feed = working(feed(turns(1..9)), 9, RUNS);
        let open = Arc::make_mut(&mut feed.open);
        open.chat.rows.live = vec![prompt(18, 9, "Do it.").into(), reply(19, 9, text).into()];
        feed
    };
    let mut chat = Chat::open(DESKTOP, live(short));
    let height = |chat: &mut Chat| chat.place(&names::reply("row-19")).size.height;
    let first = height(&mut chat);
    chat.show(live(long));
    let some = height(&mut chat);
    for _ in 0..60 {
        chat.driver.wait(FRAME);
    }
    let all = height(&mut chat);
    assert!(first <= some && some < all, "{first:?} {some:?} {all:?}");
    let working = chat.place(&names::WORKING);
    assert!(working.bottom() <= px(700.), "it stays at the end");
}

#[test]
fn a_very_long_reply_says_that_it_was_capped() {
    let long = "word ".repeat(7_000);
    let mut chat = Chat::open(DESKTOP, feed(vec![prompt(2, 1, "Go"), reply(3, 1, &long)]));
    assert!(chat.has(&names::capped("row-3")));
}

fn click_at(chat: &mut Chat, position: Point<Pixels>) {
    let (button, click_count) = (MouseButton::Left, 1);
    let down = MouseDownEvent {
        button,
        position,
        click_count,
        ..MouseDownEvent::default()
    };
    let up = MouseUpEvent {
        button,
        position,
        click_count,
        ..MouseUpEvent::default()
    };
    chat.driver.move_mouse(position);
    chat.driver.update(|window, cx| {
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
    });
    chat.driver.update(|window, cx| {
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
    });
}

#[test]
fn links_open_pages_and_files() {
    let text = "[page](https://example.com/a) [file](src/main.rs)";
    let mut own = feed(vec![prompt(2, 1, "Go"), reply(3, 1, text)]);
    let folder = Some("/work".into());
    own.known = Arc::new(Known {
        folder,
        ..Known::default()
    });
    let mut chat = Chat::open(DESKTOP, own);
    let reply = chat.place(&names::reply("row-3"));
    for x in (0..200).step_by(4) {
        let place = point(reply.left() + px(x as f32), reply.top() + px(22.));
        click_at(&mut chat, place);
    }
    let mut files = chat.files.borrow().clone();
    files.dedup();
    assert_eq!(files, ["https://example.com/a", "/work/src/main.rs"]);
}

#[test]
fn a_link_opens_a_program_that_is_allowed() {
    let text = "[editor](vscode://file/a)";
    let own = feed(vec![prompt(2, 1, "Go"), reply(3, 1, text)]);
    let mut chat = Chat::open(DESKTOP, own);
    let kept = r#"{"version":1,"allowedProtocols":["vscode:"]}"#;
    chat.driver
        .update(|_, cx| storage(cx).write("@paseo:external-protocols", kept));
    let reply = chat.place(&names::reply("row-3"));
    let place = point(reply.left() + px(10.), reply.top() + px(22.));
    click_at(&mut chat, place);
    assert_eq!(chat.driver.opened_url().as_deref(), Some("vscode://file/a"));
}

#[test]
fn a_link_to_a_file_says_where_it_leads() {
    let mut own = feed(vec![prompt(2, 1, "Go"), reply(3, 1, "`main.rs:7`")]);
    own.known = Arc::new(Known {
        folder: Some("/work".into()),
        ..Known::default()
    });
    let mut chat = Chat::open(DESKTOP, own);
    let reply = chat.place(&names::reply("row-3"));
    // The second text of the chat, as the texts are counted.
    let text = usize::MAX / 2 + (1 << 24);
    let tooltip = Name::of("link-tooltip", format!("{text}-0-0"));
    chat.driver
        .move_mouse(reply.origin + point(px(20.), px(24.)));
    chat.driver.wait(Duration::from_millis(500));
    assert_eq!(*chat.files.borrow(), ["look up main.rs"]);
    assert!(!chat.has(&tooltip));

    let Lead::LookFor(search) = Lead::of("main.rs:7", Origin::Code, Some("/work"), None) else {
        panic!("a search");
    };
    let view = chat.view.clone();
    let found = "src/main.rs".to_owned();
    chat.driver
        .update(|_, cx| view.update(cx, |view, cx| view.found_file(&search, found, cx)));
    chat.settle();
    assert!(chat.has(&tooltip));
}

#[test]
fn a_selection_goes_across_replies() {
    let rows = [
        prompt(2, 1, "Go"),
        reply(3, 1, "First **one**."),
        prompt(4, 2, "Go on"),
        reply(5, 2, "Second one."),
    ];
    let mut chat = Chat::open(DESKTOP, feed(rows.into()));
    let first = chat.place(&names::reply("row-3"));
    let second = chat.place(&names::reply("row-5"));
    let start = point(first.left() + px(1.), first.center().y);
    let end = point(second.right() - px(1.), second.center().y);
    let left = Some(MouseButton::Left);
    chat.driver.update(|window, cx| {
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position: start,
            click_count: 1,
            ..MouseDownEvent::default()
        };
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
    });
    for position in [second.origin, end] {
        chat.driver.update(|window, cx| {
            let to = MouseMoveEvent {
                position,
                pressed_button: left,
                ..MouseMoveEvent::default()
            };
            window.dispatch_event(PlatformInput::MouseMove(to), cx);
        });
        chat.settle();
    }
    chat.driver.press("secondary-c");
    let copied = chat.driver.update(|_, cx| cx.read_from_clipboard());
    let copied = copied.and_then(|item| item.text()).unwrap_or_default();
    // Only the letters, because a browser does so for more than one message.
    assert_eq!(copied, "First one.\n\nGo on\nSecond one.");
}

#[test]
fn who_reads_above_is_not_moved_by_a_growing_reply() {
    let live = |text: &str| {
        let mut feed = working(feed(turns(1..9)), 9, RUNS);
        let open = Arc::make_mut(&mut feed.open);
        open.chat.rows.live = vec![prompt(18, 9, "Do it.").into(), reply(19, 9, text).into()];
        feed
    };
    let mut chat = Chat::open(DESKTOP, live("One line."));
    chat.scroll(400.);
    let before = chat.place(&question(6));
    chat.show(live(&"Another line.\n\n".repeat(20)));
    for _ in 0..60 {
        chat.driver.wait(FRAME);
        assert_eq!(chat.place(&question(6)), before);
    }
    assert!(chat.has(&names::TO_END));
}

#[test]
fn attachments_stand_above_the_text_of_a_prompt() {
    let rows = vec![
        attached(1, 1, "Look at this", &[own_picture("shot")], &[]),
        attached(2, 2, "", &[own_picture("other")], &[]),
        prompt(3, 3, "Look at this"),
    ];
    let mut chat = Chat::open(DESKTOP, feed(rows));
    let line = chat.place(&attachments::line("row-1"));
    let first = chat.place(&names::prompt("row-1"));
    let plain = chat.place(&names::prompt("row-3"));
    assert_eq!(line.top() - first.top(), px(16.));
    assert_eq!(line.size.height, px(28.));
    assert_eq!(first.size.height - plain.size.height, px(28. + 8.));
    let bare = chat.place(&names::prompt("row-2"));
    assert_eq!(bare.size.height, px(16. + 28. + 16. + 8. + 24.));
    assert!(chat.has(&names::prompt_time("row-2")));
    assert!(!chat.has(&names::copy_prompt("row-2")));

    chat.driver.click(&attachments::open("row-1", "image:shot"));
    assert_eq!(*chat.files.borrow(), ["a picture"]);
}

#[test]
fn attachments_without_room_are_in_a_list() {
    let files = ["plan.md", "data.csv", "more.csv", "rules.txt"].map(file);
    let row = attached(1, 1, "Read these", &[own_picture("shot")], &files);
    let mut chat = Chat::open(PHONE, feed(vec![row]));
    let summary = chat.driver.heard(&attachments::summary("row-1"));
    let summary = summary.expect("they do not fit").label;
    assert_eq!(
        summary.as_deref(),
        Some("5 attachments, 1 image, 1 MD, 2 CSV, 1 TXT")
    );
    chat.driver.click(&attachments::summary("row-1"));
    chat.driver.wait(Duration::from_secs(1));
    chat.driver
        .click(&attachments::open_row("row-1", "image:shot"));
    assert_eq!(*chat.files.borrow(), ["a picture"]);
}

#[test]
fn attachments_count_for_a_long_prompt() {
    // Ten lines have room without the attachments, and not with them.
    let text = "One line\n".repeat(10);
    let text = text.trim_end();
    let rows = vec![
        prompt(1, 1, text),
        attached(2, 2, text, &[own_picture("shot")], &[]),
    ];
    let mut chat = Chat::open(DESKTOP, feed(rows));
    let (plain, long) = (names::prompt("row-1"), names::prompt("row-2"));
    assert!(!chat.has(&names::more("row-1")));
    let before = chat.place(&long).size.height;
    chat.driver.click(&names::more("row-2"));
    chat.settle();
    let after = chat.place(&long).size.height;
    assert!(after > before);
    // The button is there as well.
    assert!(after > chat.place(&plain).size.height + px(36.));
}

#[test]
fn a_picture_in_a_reply_can_be_written_out() {
    // One of a single pixel, which is shown as it is, and one that is broken.
    let pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    for (code, expected) in [(pixel, vec!["a picture"]), ("iVBORw0", vec![])] {
        let text = format!("Look:\n\n![A pixel](data:image/png;base64,{code})");
        let mut chat = Chat::open(
            DESKTOP,
            feed(vec![prompt(1, 1, "Draw"), reply(2, 1, &text)]),
        );
        chat.settle();
        let place = chat.place(&names::reply("row-2"));
        let on_it = point(px(0.5), place.size.height - px(10.));
        chat.driver.click_at(place.origin + on_it);
        assert_eq!(*chat.files.borrow(), expected);
    }
}

#[test]
fn a_picture_in_a_reply_comes_from_the_web() {
    for (site, expected) in [("pictures", vec!["a picture"]), ("nothing", vec![])] {
        let text = format!("Look:\n\n![A sun](https://{site}.test/sun.svg)");
        let mut chat = Chat::open(
            DESKTOP,
            feed(vec![prompt(1, 1, "Draw"), reply(2, 1, &text)]),
        );
        chat.settle();
        let place = chat.place(&names::reply("row-2"));
        let on_it = point(px(5.), place.size.height - px(15.));
        chat.driver.click_at(place.origin + on_it);
        assert_eq!(*chat.files.borrow(), expected);
    }
}

#[test]
fn a_picture_in_a_reply_comes_from_the_daemon() {
    let text = "Look:\n\n![A drawing](/work/drawing.svg)";
    let mut chat = Chat::open(DESKTOP, feed(vec![prompt(1, 1, "Draw"), reply(2, 1, text)]));
    chat.settle();
    let place = chat.place(&names::reply("row-2"));
    // It is 40 by 20, and in the lower half.
    chat.driver
        .click_at(place.origin + point(px(10.), place.size.height - px(10.)));
    assert_eq!(*chat.files.borrow(), ["a picture"]);
}
