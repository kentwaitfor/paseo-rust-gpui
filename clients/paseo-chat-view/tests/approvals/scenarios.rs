//! What Paseo's own tests in a browser do with these cards.

use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Point};

use super::*;

fn linked() -> Approval {
    let option = |label: &str, about: Option<&str>| json!({ "label": label, "description": about });
    let logs = "Logs are at https://example.com/logs if sign-in fails.";
    let rules = "Rules: https://example.com/lint";
    asked(json!({
        "id": "q", "provider": "mock", "name": "MockQuestions", "kind": "question",
        "input": { "questions": [
            {
                "question": "Read [guide](https://example.com/setup). Done?", "header": "sign-in",
                "options": [
                    option("Done", Some(logs)),
                    option("[status](https://example.com/status)", None),
                ],
                "multiSelect": false,
            },
            {
                "question": "Which checks should run?", "header": "checks",
                "options": [option("Lint", Some(rules)), option("Typecheck", None)],
                "multiSelect": true,
            },
        ] },
    }))
}

struct Mouse<'a>(&'a mut Chat);

impl Mouse<'_> {
    fn send(&mut self, event: PlatformInput) {
        let update = |window: &mut gpui::Window, cx: &mut gpui::App| {
            window.dispatch_event(event, cx);
        };
        self.0.driver.update(update);
    }

    fn down(&mut self, position: Point<Pixels>, click_count: usize) {
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count,
            ..MouseDownEvent::default()
        }));
    }

    fn up(&mut self, position: Point<Pixels>, click_count: usize) {
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count,
            ..MouseUpEvent::default()
        }));
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.down(from, 1);
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position: to,
            pressed_button: Some(MouseButton::Left),
            ..MouseMoveEvent::default()
        }));
        self.up(to, 1);
    }

    fn click(&mut self, at: Point<Pixels>, times: usize) {
        self.0.driver.move_mouse(at);
        for time in 1..=times {
            self.down(at, time);
            self.up(at, time);
        }
        self.0.settle();
    }
}

/// Where the label of a choice starts, and the line below it.
fn starts(chat: &mut Chat, choice: usize) -> [Point<Pixels>; 2] {
    let row = chat.place(&names::choice("q", choice));
    let start = row.origin + point(px(42.), px(18.));
    [start, start + point(px(0.), px(24.))]
}

fn is_chosen(chat: &mut Chat, choice: usize) -> bool {
    let heard = chat.driver.heard(&names::choice("q", choice));
    heard.and_then(|row| row.is_on) == Some(true)
}

fn copied(chat: &mut Chat) -> String {
    chat.driver.press("secondary-c");
    let copied = chat.driver.update(|_, cx| cx.read_from_clipboard());
    copied.and_then(|item| item.text()).unwrap_or_default()
}

#[test]
fn links_in_questions_and_choices_open_without_an_answer() {
    let mut chat = Chat::open(WIDE, vec![linked()]);
    let question = chat.place(&names::current_question("q"));
    let setup = question.origin + point(px(50.), px(10.));
    let [status, _] = starts(&mut chat, 1);
    let [_, about] = starts(&mut chat, 0);
    Mouse(&mut chat).click(setup, 1);
    Mouse(&mut chat).click(status, 1);
    // The address is somewhere in the line.
    for x in (100..200).step_by(10) {
        Mouse(&mut chat).click(about + point(px(x as f32), px(0.)), 1);
        if chat.pages.borrow().len() > 2 {
            break;
        }
    }
    let pages = ["setup", "status", "logs"].map(|page| format!("https://example.com/{page}"));
    assert_eq!(*chat.pages.borrow(), pages);
    assert!(!is_chosen(&mut chat, 1));
}

#[test]
fn a_double_click_chooses_once() {
    let mut chat = Chat::open(WIDE, vec![linked()]);
    let [done, _] = starts(&mut chat, 0);
    Mouse(&mut chat).click(done, 2);
    assert!(is_chosen(&mut chat, 0));
    chat.click(&names::go_on("q"));
    assert!(!is_chosen(&mut chat, 0) && !is_chosen(&mut chat, 1));
    let [typecheck, _] = starts(&mut chat, 1);
    Mouse(&mut chat).click(typecheck, 2);
    assert!(
        is_chosen(&mut chat, 1),
        "the second click takes nothing back"
    );
    Mouse(&mut chat).click(typecheck, 1);
    assert!(!is_chosen(&mut chat, 1));
    chat.click(&names::go_to_question("q", 0));
    assert!(is_chosen(&mut chat, 0));
}

#[test]
fn the_text_about_a_choice_can_be_selected() {
    let mut chat = Chat::open(WIDE, vec![linked()]);
    let [_, about] = starts(&mut chat, 0);
    let row = chat.place(&names::choice("q", 0));
    let end = point(row.right() - px(14.), about.y);
    Mouse(&mut chat).drag(about - point(px(3.), px(0.)), end);
    let text = copied(&mut chat);
    assert!(
        text.starts_with("Logs are at") && text.ends_with("if sign-in fails."),
        "{text}"
    );
    assert!(!is_chosen(&mut chat, 0), "dragging is no click");
    Mouse(&mut chat).click(about, 2);
    assert_eq!(copied(&mut chat), "Logs");
    assert!(is_chosen(&mut chat, 0));
    assert_eq!(
        chat.label(&names::go_on("q")),
        "Next",
        "it is still the same one"
    );
}

#[test]
fn the_text_of_a_question_can_be_selected() {
    let mut chat = Chat::open(WIDE, vec![linked()]);
    let question = chat.place(&names::current_question("q"));
    let y = question.center().y;
    let (from, to) = (question.left() + px(1.), question.right() - px(1.));
    Mouse(&mut chat).drag(point(from, y), point(to, y));
    let text = "Read [guide](https://example.com/setup). Done?";
    assert_eq!(copied(&mut chat), text);
    assert!(!is_chosen(&mut chat, 0));
    assert!(chat.pages.borrow().is_empty());
}

#[test]
fn long_questions_leave_their_buttons_in_sight() {
    let preview = "fn page() {}\n".repeat(30);
    let options =
        ["Tabs", "Split", "Single page"].map(|label| json!({ "label": label, "preview": preview }));
    let long = asked(json!({
        "id": "q", "provider": "mock", "name": "MockQuestions", "kind": "question",
        "input": { "questions": [
            { "question": "Which layout?", "header": "layout", "options": options, "multiSelect": false },
        ] },
    }));
    for (width, height) in [(1280., 720.), (1024., 576.), (375., 667.)] {
        let mut chat = Chat::open(size(px(width), px(height)), vec![long.clone()]);
        let is_in_sight = |chat: &mut Chat, name: Name| {
            let place = chat.place(&name);
            place.top() >= px(0.) && place.bottom() <= px(height)
        };
        assert!(is_in_sight(&mut chat, names::current_question("q")));
        assert!(is_in_sight(&mut chat, names::dismiss_questions("q")));
        assert!(is_in_sight(&mut chat, names::go_on("q")));
        assert!(chat.place(&names::questions("q")).size.height <= px(height * 0.45));
        // The last one is below what shows of the card.
        chat.driver.press("tab");
        let body = chat.place(&names::questions_body("q"));
        let last = names::choice("q", 2);
        for _ in 0..40 {
            if chat.place(&last).top() + px(20.) < body.bottom() {
                break;
            }
            // Beside the previews, which scroll themselves.
            let beside = body.origin + point(px(12.), body.size.height - px(12.));
            chat.scroll_at(beside, -60.);
        }
        let place = chat.place(&last);
        Mouse(&mut chat).click(place.origin + point(px(60.), px(12.)), 1);
        assert!(is_chosen(&mut chat, 2));
        assert_eq!(chat.label(&names::go_on("q")), "Submit");
        assert!(is_in_sight(&mut chat, names::go_on("q")));
    }
}

#[test]
fn a_long_action_has_several_lines_in_its_card() {
    let long = "Use built-in relative date (recommended): it follows the language of the system, \
                but no seconds are possible on macOS 14.";
    let action = |id: &str, label: &str| json!({ "id": id, "label": label, "behavior": "allow" });
    let wide = asked(json!({
        "id": "p", "provider": "mock", "name": "Pick", "kind": "tool", "title": "Pick",
        "actions": [action("long", &long.repeat(2)), action("short", "Custom")],
    }));
    let mut chat = Chat::open(WIDE, vec![wide]);
    let card = chat.place(&names::approval("p"));
    let [button, short] = ["long", "short"].map(|id| chat.place(&names::approval_action("p", id)));
    assert!(button.right() <= card.right() - px(13.));
    assert!(button.size.height > short.size.height);
    chat.click(&names::approval_action("p", "long"));
    assert_eq!(chat.take()[0][1]["selectedActionId"], "long");
}

/// From `agent-scroll-return.spec.ts`.
#[test]
fn keys_in_an_answer_do_not_move_the_chat() {
    let question = asked(json!({
        "id": "q", "provider": "mock", "name": "MockQuestions", "kind": "question",
        "input": { "questions": [
            { "question": "What is the address?", "header": "address", "options": [] },
        ] },
    }));
    let with = |turns: std::ops::Range<i64>, approvals| Feed {
        approvals,
        waits_for_permission: true,
        ..feed(sample::turns(turns))
    };
    let mut chat = Chat::open(PHONE, vec![]);
    chat.feed(with(1..20, vec![question]));
    let answer = names::own_answer("q");
    chat.click(&answer);
    chat.driver.type_text("https://example.com/project");
    chat.settle();
    let before = chat.place(&answer);
    let from = before.center();
    Mouse(&mut chat).drag(from, from + point(px(20.), px(-3.)));
    chat.driver.press("home");
    chat.driver.press("up");
    chat.settle();
    assert_eq!(chat.place(&answer), before);
    chat.feed(with(1..22, vec![]));
    let last = names::reply("row-43");
    let end = chat.place(&last).bottom();
    assert!(end < PHONE.height && end > px(700.), "it follows: {end:?}");
}
