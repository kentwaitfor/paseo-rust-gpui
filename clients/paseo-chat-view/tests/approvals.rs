//! The cards that wait for the user. Texts have no real size here, so these look at what does not
//! depend on it. The places come from Paseo's own screens.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;
#[path = "approvals/scenarios.rs"]
mod scenarios;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Bounds, Entity, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, Size, point, px, size,
};
use paseo_chat::{Approval, approval};
use paseo_chat_view::{ChatEvent, ChatView, Feed, names};
use paseo_protocol::AgentPermissionResponse;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use sample::{album, at, feed};
use serde_json::{Value, json, to_value};

/// The column is as wide as it gets.
const WIDE: Size<Pixels> = size(px(900.), px(900.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));

type Answers = Rc<RefCell<Vec<(String, AgentPermissionResponse)>>>;

struct Chat {
    driver: Driver,
    view: Entity<ChatView>,
    answers: Answers,
    /// Those that it wanted to open.
    pages: Rc<RefCell<Vec<String>>>,
}

fn asked(request: Value) -> Approval {
    let request = serde_json::from_value(request).expect("a request");
    approval(&request).expect("something to show")
}

fn asks(approvals: Vec<Approval>) -> Feed {
    Feed {
        approvals,
        waits_for_permission: true,
        ..feed(vec![])
    }
}

impl Chat {
    fn open(size: Size<Pixels>, approvals: Vec<Approval>) -> Self {
        let answers = Answers::default();
        let pages = Rc::<RefCell<Vec<String>>>::default();
        let mut entity = None;
        let driver = Driver::open(size, Preference::Auto, |_, cx| {
            let view = ChatView::new(asks(approvals), album(cx), |_| at(100_000), cx);
            let (heard, wanted) = (answers.clone(), pages.clone());
            cx.subscribe_self(move |_, event, _| {
                if let ChatEvent::Answer { request, response } = event {
                    heard.borrow_mut().push((request.clone(), response.clone()));
                }
                if let ChatEvent::OpenPage(page) = event {
                    wanted.borrow_mut().push(page.clone());
                }
            })
            .detach();
            entity = Some(cx.entity());
            view
        });
        let mut chat = Self {
            driver,
            view: entity.expect("it was opened"),
            answers,
            pages,
        };
        chat.settle();
        chat
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    /// Turns the wheel. Less than zero goes down.
    fn scroll_at(&mut self, position: Point<Pixels>, by: f32) {
        self.driver.update(|window, cx| {
            let event = ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(by))),
                ..ScrollEvent::default()
            };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        });
        self.settle();
    }

    fn show(&mut self, approvals: Vec<Approval>) {
        self.feed(asks(approvals));
    }

    fn feed(&mut self, feed: Feed) {
        self.driver
            .update(|_, cx| self.view.update(cx, |view, cx| view.show(feed, cx)));
        self.settle();
    }

    fn answered(&mut self, request: &str, is_ok: bool) {
        self.driver.update(|_, cx| {
            self.view
                .update(cx, |view, cx| view.answered(request, is_ok, cx));
        });
        self.settle();
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.settle();
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn label(&mut self, name: &Name) -> String {
        let heard = self.driver.heard(name).expect("it is there");
        heard.label.unwrap_or_default()
    }

    /// Takes what was answered since the last time.
    fn take(&mut self) -> Vec<Value> {
        let answers = self.answers.take();
        let json = |(request, response)| json!([request, to_value(response).expect("JSON")]);
        answers.into_iter().map(json).collect()
    }

    #[track_caller]
    fn place(&mut self, name: &Name) -> Bounds<Pixels> {
        let place = self.driver.find(name);
        place.unwrap_or_else(|| panic!("there is no {}", name.as_str()))
    }

    /// The first two are beside each other, or the second is below the first over the whole width.
    #[track_caller]
    fn has_buttons(&mut self, card: &Name, buttons: [&Name; 2], is_compact: bool) {
        let card = self.place(card);
        let [first, second] = buttons.map(|name| self.place(name));
        assert_eq!(first.left() - card.left(), px(13.));
        assert_eq!(card.bottom() - second.bottom(), px(13.));
        if is_compact {
            assert_eq!(second.top() - first.bottom(), px(8.));
            for button in [first, second] {
                assert_eq!(button.size.width, card.size.width - px(26.));
            }
        } else {
            assert_eq!(first.top(), second.top());
            assert_eq!(second.left() - first.right(), px(8.));
        }
    }
}

fn plan() -> Approval {
    let action = |id: &str, label: &str, behavior: &str, variant: &str| json!({ "id": id, "label": label, "behavior": behavior, "variant": variant });
    asked(json!({
        "id": "p", "provider": "mock", "name": "MockPlanApproval", "kind": "plan",
        "title": "Plan",
        "description": "Review the proposed plan before implementation starts.",
        "input": { "plan": "1. Add a note.\n2. Run it.\n3. Verify the diff." },
        "actions": [
            action("implement", "Implement", "allow", "primary"),
            action("dismiss", "Dismiss", "deny", "secondary"),
        ],
    }))
}

fn questions() -> Approval {
    let labels = |labels: &[&str]| -> Vec<Value> {
        let options = labels.iter().map(|label| json!({ "label": label }));
        options.collect()
    };
    asked(json!({
        "id": "q", "provider": "mock", "name": "MockQuestions", "kind": "question",
        "input": { "questions": [
            {
                "question": "Which surface should this apply to?", "header": "surface",
                "options": labels(&["App", "Desktop"]), "multiSelect": false,
            },
            {
                "question": "Which rollout should we use?", "header": "rollout",
                "options": labels(&["Immediately", "Behind feature flag"]), "multiSelect": true,
            },
            {
                "question": "What success criteria should we use?", "header": "success",
                "options": [], "multiSelect": false, "placeholder": "Describe success...",
            },
        ] },
    }))
}

fn implement() -> Name {
    names::approval_action("p", "implement")
}

fn dismiss() -> Name {
    names::approval_action("p", "dismiss")
}

#[test]
fn a_plan_stands_as_in_the_original() {
    for (window, is_compact, width) in [(WIDE, false, 804.), (PHONE, true, 358.)] {
        let mut chat = Chat::open(window, vec![plan()]);
        let card = names::approval("p");
        assert_eq!(chat.place(&card).size.width, px(width));
        chat.has_buttons(&card, [&implement(), &dismiss()], is_compact);
        let question = chat.place(&names::approval_question("p"));
        assert_eq!(chat.place(&implement()).top() - question.bottom(), px(12.));
    }
}

#[test]
fn questions_stand_as_in_the_original() {
    for (window, is_compact, width) in [(WIDE, false, 804.), (PHONE, true, 358.)] {
        let mut chat = Chat::open(window, vec![questions()]);
        let name = names::questions("q");
        let buttons = [&names::dismiss_questions("q"), &names::go_on("q")];
        chat.has_buttons(&name, buttons, is_compact);
        let card = chat.place(&name);
        let row = chat.place(&names::questions_row("q"));
        assert_eq!(row.origin - card.origin, point(px(13.), px(13.)));
        let body = chat.place(&names::questions_body("q"));
        assert_eq!(body.origin.x - card.origin.x, px(10.));
        assert_eq!(body.top() - row.bottom(), px(9.));
        assert_eq!(body.size, size(px(width - 20.), px(118.)));
        let question = chat.place(&names::current_question("q"));
        assert_eq!(question.origin - body.origin, point(px(15.), px(3.)));
        assert_eq!(question.size, size(px(width - 50.), px(20.)));
        let dismiss = chat.place(buttons[0]);
        assert_eq!(dismiss.top() - body.bottom(), px(9.));
    }
}

#[test]
fn an_action_is_sent_once() {
    let mut chat = Chat::open(WIDE, vec![plan()]);
    chat.click(&implement());
    chat.click(&dismiss());
    let chosen = json!({ "behavior": "allow", "selectedActionId": "implement" });
    assert_eq!(chat.take(), [json!(["p", chosen])]);

    chat.answered("p", false);
    chat.click(&dismiss());
    let answers = chat.take();
    assert_eq!(answers[0][1]["behavior"], "deny");
    chat.answered("p", true);
    chat.show(vec![]);
    assert!(!chat.has(&names::approval("p")));
}

#[test]
fn a_plan_can_be_closed() {
    let mut chat = Chat::open(WIDE, vec![plan()]);
    let toggle = names::plan_toggle("p");
    let height = |chat: &mut Chat| {
        let card = chat.driver.find(&names::approval("p"));
        card.expect("the card is there").size.height
    };
    let open = height(&mut chat);
    chat.click(&toggle);
    assert!(height(&mut chat) < open - px(60.));
    assert!(chat.has(&implement()));
    chat.click(&toggle);
    assert_eq!(height(&mut chat), open);
}

#[test]
fn questions_are_answered_one_after_the_other() {
    let mut chat = Chat::open(WIDE, vec![questions()]);
    let next = names::go_on("q");
    chat.click(&next);
    assert!(chat.has(&names::choice("q", 1)), "nothing is chosen yet");
    assert_eq!(chat.label(&names::choice("q", 0)), "App");

    chat.click(&names::choice("q", 1));
    assert_eq!(chat.label(&next), "Next");
    chat.click(&next);
    assert_eq!(chat.label(&names::choice("q", 0)), "Immediately");
    chat.click(&names::choice("q", 0));
    chat.click(&names::choice("q", 1));
    chat.click(&next);

    assert!(!chat.has(&names::choice("q", 0)));
    assert_eq!(chat.label(&next), "Submit");
    chat.click(&names::own_answer("q"));
    chat.driver.type_text("It");
    // The chat scrolls with it otherwise.
    chat.driver.press("space");
    chat.driver.type_text("works");
    chat.settle();
    chat.driver.press("enter");
    let answers = chat.take();
    let said = &answers[0][1]["updatedInput"]["answers"];
    assert_eq!(said["surface"], "Desktop");
    assert_eq!(said["rollout"], "Immediately, Behind feature flag");
    assert_eq!(said["success"], "It works");
    chat.click(&next);
    assert!(chat.take().is_empty(), "it is on its way");
}

#[test]
fn what_did_not_arrive_can_be_sent_again() {
    let mut chat = Chat::open(WIDE, vec![questions()]);
    let error = names::questions_error("q");
    let dismiss = names::dismiss_questions("q");
    chat.click(&names::choice("q", 0));
    chat.click(&dismiss);
    assert_eq!(chat.take().len(), 1);
    assert!(!chat.has(&error));
    chat.answered("q", false);
    assert!(chat.has(&error));
    // The same questions again change nothing.
    chat.show(vec![questions()]);
    assert!(chat.has(&error));
    chat.click(&dismiss);
    assert!(!chat.has(&error));
    assert_eq!(chat.take()[0][1]["behavior"], "deny");
}
