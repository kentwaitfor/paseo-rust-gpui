//! Picks issues and pull requests, and writes links to them.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, div, px, size};
use paseo_client::references::{Found, Kind, Reference};
use paseo_composer_view::names::REFERENCES;
use paseo_composer_view::{ReferenceEvent, References, Repository};
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, Named};
use paseo_ui::picker::NOTHING_FOUND;
use paseo_ui::theme::Preference;

const WINDOW: Size<Pixels> = size(px(1000.), px(700.));
const BUTTON: Name = Name::new("button");
const ISSUE: Reference = Reference {
    kind: Kind::Issue,
    number: 17,
};
const PULL: Reference = Reference {
    kind: Kind::ChangeRequest,
    number: 42,
};

struct Page(Entity<References>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picker = self.0.read(cx).picker().clone();
        let button = div().named(BUTTON).size(px(28.)).child(picker);
        div()
            .size_full()
            .child(div().absolute().left(px(300.)).top(px(600.)).child(button))
    }
}

struct Person {
    driver: Driver,
    references: Entity<References>,
    heard: Rc<RefCell<Vec<ReferenceEvent>>>,
}

fn found(reference: Reference, title: &str, forge: &str) -> Found {
    let kind = match reference.kind {
        Kind::Issue => "issue",
        Kind::ChangeRequest => "change_request",
    };
    let item = serde_json::json!({
        "kind": kind, "forge": forge, "number": reference.number, "title": title,
        "url": "https://example.com", "body": null,
    });
    serde_json::from_value(item).expect("something that was found")
}

fn both(forge: &str) -> Vec<Found> {
    vec![
        found(ISSUE, "Fix focus outline", forge),
        found(PULL, "Wire enter", forge),
    ]
}

fn option(index: usize) -> Name {
    Name::of(REFERENCES.as_str(), format!("option-{index}"))
}

impl Person {
    fn new(forge: Option<&str>) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(vec![]));
        let (out, events) = (made.clone(), heard.clone());
        let driver = Driver::open(WINDOW, Preference::Auto, move |_, cx| {
            let references = cx.new(References::new);
            cx.subscribe(&references, move |_: &mut Page, _, event, _| {
                events.borrow_mut().push(ReferenceEvent::clone(event));
            })
            .detach();
            out.replace(Some(references.clone()));
            Page(references)
        });
        let references = made.take().expect("it was made");
        let mut own = Self {
            driver,
            references,
            heard,
        };
        let repository = Repository {
            host: "a".into(),
            folder: "/repo".into(),
            remote: Some("git@github.com:acme/paseo.git".into()),
            forge: forge.map(str::to_owned),
            is_connected: true,
        };
        own.tell(|references, cx| references.show(repository, "", cx));
        own
    }

    fn tell(&mut self, tell: impl FnOnce(&mut References, &mut Context<References>)) {
        let references = self.references.clone();
        self.driver.update(|_, cx| references.update(cx, tell));
    }

    fn open(&mut self) {
        let references = self.references.clone();
        self.driver.update(|window, cx| {
            references.update(cx, |references, cx| references.open(window, cx));
        });
    }

    fn heard(&self) -> Vec<ReferenceEvent> {
        self.heard.take()
    }

    fn says(&mut self, name: &Name) -> String {
        let heard = self.driver.heard(name).expect("it is there");
        heard.label.unwrap_or_default()
    }
}

fn search(text: &str) -> ReferenceEvent {
    ReferenceEvent::Search(text.into())
}

#[test]
fn what_is_picked_goes_with_the_message_and_away_again() {
    let mut person = Person::new(None);
    person.open();
    assert_eq!(person.heard(), [search("")]);
    assert!(person.driver.find(&NOTHING_FOUND).is_some());
    person.tell(|references, cx| references.answered("", Some(both("github")), cx));
    assert_eq!(person.says(&option(0)), "#17 Fix focus outline");
    person.driver.press("enter");
    let first = both("github").remove(0);
    assert_eq!(person.heard(), [ReferenceEvent::Add(Box::new(first))]);
    person.tell(|references, cx| references.changed("", [ISSUE], cx));
    // What was found is still new.
    person.open();
    person.driver.click(&option(0));
    assert_eq!(person.heard(), [ReferenceEvent::Remove(ISSUE)]);
}

#[test]
fn each_text_is_searched_and_an_old_answer_is_not_shown() {
    let mut person = Person::new(None);
    person.open();
    person.driver.type_text("en");
    assert_eq!(person.heard(), [search(""), search("e"), search("en")]);
    person.tell(|references, cx| references.answered("e", Some(both("github")), cx));
    assert!(person.driver.find(&option(0)).is_none());
    person.driver.press("enter");
    assert!(person.heard().is_empty());
    person.tell(|references, cx| references.answered("en", Some(both("github")), cx));
    assert!(person.driver.find(&option(1)).is_some());
}

#[test]
fn gitlab_has_its_own_words() {
    let mut person = Person::new(Some("gitlab"));
    person.open();
    person.tell(|references, cx| references.answered("", Some(both("gitlab")), cx));
    assert_eq!(person.says(&option(1)), "!42 Wire enter");
    let field = Name::of(REFERENCES.as_str(), "search");
    assert_eq!(person.says(&field), "Search issues and MRs...");
}

#[test]
fn a_link_brings_what_it_points_at() {
    let mut person = Person::new(None);
    let text = "See https://github.com/acme/paseo/pull/42.";
    person.tell(|references, cx| references.changed(text, [], cx));
    assert_eq!(person.heard(), [ReferenceEvent::Linked], "no search yet");
    person.driver.wait(Duration::from_millis(300));
    assert_eq!(person.heard(), [search("42")]);
    person.tell(|references, cx| references.answered("42", Some(both("github")), cx));
    let pull = both("github").remove(1);
    assert_eq!(person.heard(), [ReferenceEvent::Attach(vec![pull])]);
    // Whoever takes it away means it.
    person.tell(|references, cx| {
        references.changed(text, [PULL], cx);
        references.refuse(PULL);
        references.changed(text, [], cx);
    });
    person.driver.wait(Duration::from_secs(1));
    assert!(person.heard().is_empty());
}
