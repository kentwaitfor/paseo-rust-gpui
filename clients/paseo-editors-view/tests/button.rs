//! Uses the button as a person would, without a window and without starting anything.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Context, Entity, px, size};
use paseo_editors::{Icon, Kind, Offer};
use paseo_editors_view::{OpenButton, OpenEvent, Opens, Shown, names};
use paseo_references::Page;
use paseo_ui::driver::Driver;
use paseo_ui::theme::Preference;

struct Person {
    driver: Driver,
    button: Entity<OpenButton>,
    heard: Rc<RefCell<Vec<OpenEvent>>>,
}

const CURSOR: Offer = Offer {
    id: "cursor",
    label: "Cursor",
    kind: Kind::Editor,
    icon: Icon::Picture("cursor.png"),
};
const FILES: Offer = Offer {
    id: "file-manager",
    label: "Files",
    kind: Kind::FileManager,
    icon: Icon::Folder,
};
const ADDRESS: &str = "https://github.com/me/app/tree/main";

fn all() -> Shown {
    Shown {
        programs: vec![CURSOR, FILES],
        page: Some(Page {
            forge: "github".into(),
            address: ADDRESS.into(),
        }),
        wanted: None,
        file: None,
    }
}

impl Person {
    fn sees(shown: Shown) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(vec![]));
        let (out, events) = (made.clone(), heard.clone());
        let area = size(px(800.), px(600.));
        let driver = Driver::open(area, Preference::Auto, move |_, cx| {
            let me = cx.entity();
            let hear =
                move |_: &mut OpenButton, _, event: &OpenEvent, _: &mut Context<OpenButton>| {
                    events.borrow_mut().push(event.clone());
                };
            cx.subscribe(&me, hear).detach();
            out.replace(Some(me));
            let mut button = OpenButton::new(cx);
            button.show(shown, cx);
            button
        });
        let button = made.take().expect("it was made");
        Self {
            driver,
            button,
            heard,
        }
    }

    fn tell(&mut self, tell: impl FnOnce(&mut OpenButton, &mut Context<OpenButton>)) {
        let button = self.button.clone();
        self.driver.update(|_, cx| button.update(cx, tell));
    }

    fn opens_with_one_press(&mut self) -> Vec<OpenEvent> {
        self.driver.click(&names::FIRST);
        self.heard.take()
    }

    fn label(&mut self) -> String {
        let heard = self.driver.heard(&names::FIRST).expect("it is there");
        heard.label.expect("it has one")
    }
}

#[test]
fn one_press_opens_the_first_program_or_the_wanted_one() {
    let mut person = Person::sees(all());
    assert_eq!(person.label(), "Open workspace in Cursor");
    let cursor = [OpenEvent::Open(Opens::Program("cursor"))];
    assert_eq!(person.opens_with_one_press(), cursor);

    let wanted = |id: &str| Shown {
        wanted: Some(id.into()),
        file: Some("main.rs".into()),
        ..all()
    };
    person.tell(|button, cx| button.show(wanted("github"), cx));
    assert_eq!(person.label(), "Open main.rs in GitHub");
    let page = [OpenEvent::Open(Opens::Page(ADDRESS.into()))];
    assert_eq!(person.opens_with_one_press(), page);

    person.tell(|button, cx| button.show(wanted("gone"), cx));
    assert_eq!(person.opens_with_one_press(), cursor);
}

#[test]
fn a_choice_in_the_menu_opens_nothing() {
    let mut person = Person::sees(all());
    person.driver.click(&names::ARROW);
    person.driver.wait(Duration::from_millis(500));
    let places = ["cursor", "file-manager", "github"].map(|id| {
        let item = person.driver.find(&names::item(id));
        item.expect("it is in the menu").origin.y
    });
    assert!(places.is_sorted());
    person.driver.click(&names::item("file-manager"));
    person.driver.wait(Duration::from_millis(500));
    let prefers = OpenEvent::Prefer("file-manager".into());
    assert_eq!(person.heard.take(), [prefers]);
    assert!(person.driver.find(&names::MENU).is_none());
}

#[test]
fn nothing_opens_twice_at_a_time() {
    let mut person = Person::sees(all());
    person.tell(|button, cx| button.set_opening(true, cx));
    assert!(person.driver.find(&names::OPENING).is_some());
    assert_eq!(person.opens_with_one_press(), []);
    person.tell(|button, cx| button.set_opening(false, cx));
    assert!(person.driver.find(&names::OPENING).is_none());
    assert_eq!(person.opens_with_one_press().len(), 1);
}

#[test]
fn it_is_only_as_large_as_it_has_to_be() {
    let mut person = Person::sees(Shown::default());
    assert!(person.driver.find(&names::FIRST).is_none());

    let only_page = Shown {
        programs: vec![],
        ..all()
    };
    person.tell(|button, cx| button.show(only_page, cx));
    assert!(person.driver.find(&names::FIRST).is_some());
    assert!(person.driver.find(&names::ARROW).is_none());
}
