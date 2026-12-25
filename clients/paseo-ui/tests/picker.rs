//! Picks something from a list as a person would.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, Pixels, Role, Size, Window, div, px, size};
use paseo_ui::control::{Control, Ring};
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, Named};
use paseo_ui::picker::{Choice, Finds, NOTHING_FOUND, Opens, PICKER, Picker, PickerEvent};
use paseo_ui::popover::{Popover, PopoverEvent};
use paseo_ui::theme::Preference;

const WINDOW: Size<Pixels> = size(px(1000.), px(700.));
const BUTTON: Name = Name::new("button");
const OTHER: Name = Name::new("other");
const SEARCH: Name = Name::new("modes-search");
const LIST: Name = Name::new("modes-list");
const CONTENT: Name = Name::new("content");

type Heard = Rc<RefCell<Vec<PickerEvent<usize>>>>;

struct Page {
    picker: Entity<Picker<usize>>,
    left: Pixels,
    clicks: Rc<RefCell<usize>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (picker, clicks) = (self.picker.clone(), self.clicks.clone());
        let button = div().named(BUTTON).role(Role::Button).w(px(80.)).h(px(28.));
        let button = Control::new(BUTTON, button, Ring::Missing)
            .on_click(Box::new(move |_, window, cx| {
                picker.update(cx, |picker, cx| picker.toggle(window, cx));
            }))
            .into_any_element();
        let place = div().absolute().left(self.left).top(px(600.));
        let other = div()
            .named(OTHER)
            .size(px(100.))
            .on_click(move |_, _, _| *clicks.borrow_mut() += 1);
        div()
            .size_full()
            .child(other)
            .child(place.child(button).child(self.picker.clone()))
    }
}

struct Person {
    driver: Driver,
    picker: Entity<Picker<usize>>,
    heard: Heard,
    clicks: Rc<RefCell<usize>>,
}

impl Person {
    fn new(
        labels: &[&'static str],
        left: f32,
        adjust: impl FnOnce(Picker<usize>) -> Picker<usize> + 'static,
    ) -> Self {
        let made = Rc::new(RefCell::new(None));
        let (heard, clicks) = (Heard::default(), Rc::new(RefCell::new(0)));
        let (out, events, count) = (made.clone(), heard.clone(), clicks.clone());
        let labels = labels.to_vec();
        let driver = Driver::open(WINDOW, Preference::Auto, move |_, cx| {
            let picker = cx.new(|cx| {
                let picker = Picker::new(Name::new("modes"), "Mode", Opens::Above, cx);
                let mut picker = adjust(picker);
                let choices = labels.into_iter().enumerate();
                let choices = choices.map(|(index, label)| Choice::new(index, label));
                picker.show(choices.collect(), Some(1), cx);
                picker
            });
            let hear = move |_: &mut Page, _, event: &PickerEvent<usize>, _: &mut Context<Page>| {
                events.borrow_mut().push(event.clone());
            };
            cx.subscribe(&picker, hear).detach();
            out.replace(Some(picker.clone()));
            Page {
                picker,
                left: px(left),
                clicks: count,
            }
        });
        Self {
            driver,
            picker: made.take().expect("it was made"),
            heard,
            clicks,
        }
    }

    fn modes() -> Self {
        Self::new(&["Plan", "Accept edits", "Bypass"], 300., |picker| {
            picker
                .least_width(px(260.))
                .search("Search modes...", Finds::InOrder)
        })
    }

    fn open(mut self) -> Self {
        self.driver.click(&BUTTON);
        assert!(self.is_open());
        self
    }

    fn is_open(&mut self) -> bool {
        let picker = self.picker.clone();
        let is_open = self.driver.update(|_, cx| picker.read(cx).is_open());
        assert_eq!(self.driver.find(&PICKER).is_some(), is_open);
        is_open
    }

    fn picked(&self) -> Vec<usize> {
        let heard = self.heard.borrow();
        let picked = heard.iter().filter_map(|event| match event {
            PickerEvent::Picked(value) => Some(*value),
            PickerEvent::Opened | PickerEvent::Closed => None,
        });
        picked.collect()
    }

    fn place(&mut self, name: &Name) -> Bounds<Pixels> {
        self.driver.find(name).expect("it is there")
    }

    fn option(&mut self, index: usize) -> Option<Bounds<Pixels>> {
        self.driver.find(&option(index))
    }
}

fn option(index: usize) -> Name {
    Name::of("modes", format!("option-{index}"))
}

#[test]
fn it_opens_above_its_button_and_a_click_picks() {
    let mut person = Person::modes().open();
    let (button, list) = (person.place(&BUTTON), person.place(&PICKER));
    assert_eq!(list.left(), button.left());
    assert_eq!(list.bottom(), button.top() - px(5.));
    assert_eq!(list.size.width, px(260.));
    person.driver.click(&option(2));
    assert!(!person.is_open());
    let expected = [
        PickerEvent::Opened,
        PickerEvent::Picked(2),
        PickerEvent::Closed,
    ];
    assert_eq!(*person.heard.borrow(), expected);
}

#[test]
fn it_stays_in_the_window() {
    let mut person = Person::new(&["Plan", "Edit"], 910., |picker| {
        picker.least_width(px(260.))
    });
    person.driver.click(&BUTTON);
    assert_eq!(person.place(&PICKER).right(), px(1000. - 16.));
}

#[test]
fn a_press_elsewhere_only_closes_it() {
    let mut person = Person::modes().open();
    let other = person.place(&OTHER).center();
    person.driver.update(|window, cx| {
        for event in [
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                position: other,
                click_count: 1,
                ..Default::default()
            }),
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                position: other,
                click_count: 1,
                ..Default::default()
            }),
        ] {
            window.dispatch_event(event, cx);
        }
    });
    assert!(!person.is_open());
    assert_eq!(*person.clicks.borrow(), 0);
    assert!(person.picked().is_empty());
    person.driver.click(&OTHER);
    assert_eq!(*person.clicks.borrow(), 1);
}

#[test]
fn the_keyboard_searches_and_picks_and_then_goes_back() {
    let mut person = Person::modes().open();
    assert!(person.driver.has_focus(&SEARCH));
    // It begins at what is chosen, and goes around at both ends.
    person.driver.press("down down enter");
    assert_eq!(person.picked(), [0]);
    assert!(person.driver.has_focus(&BUTTON));

    let mut person = person.open();
    person.driver.press("up up enter");
    assert_eq!(person.picked(), [0, 2]);

    let mut person = person.open();
    person.driver.type_text("BY");
    assert!(person.option(0).is_none() && person.option(2).is_some());
    person.driver.press("enter");
    assert_eq!(person.picked(), [0, 2, 2]);

    // The search starts anew.
    let mut person = person.open();
    assert!(person.option(0).is_some());
    person.driver.type_text("none of them");
    assert!(person.driver.find(&NOTHING_FOUND).is_some());
    person.driver.press("down enter");
    assert!(person.is_open());
    person.driver.press("escape");
    assert!(!person.is_open());
    assert_eq!(person.picked().len(), 3);
    assert!(person.driver.has_focus(&BUTTON));
}

#[test]
fn a_list_without_a_search_has_the_keyboard_itself() {
    let mut person = Person::new(&["Low", "High"], 300., |picker| picker).open();
    assert!(person.driver.has_focus(&PICKER));
    assert!(person.driver.find(&SEARCH).is_none());
    assert!(
        person
            .driver
            .heard(&option(1))
            .is_some_and(|heard| heard.role == "ListBoxOption")
    );
    person.driver.press("tab up enter");
    assert_eq!(person.picked(), [0]);
}

#[test]
fn a_long_list_scrolls_to_what_is_active() {
    let labels = ["Another one"; 40];
    let mut person = Person::new(&labels, 300., |picker| {
        picker.search("Search...", Finds::BestFirst)
    })
    .open();
    assert_eq!(person.place(&PICKER).size.height, px(400.));
    person.driver.press("up up");
    let (list, last) = (person.place(&LIST), person.option(39).expect("it is drawn"));
    assert_eq!(last.bottom(), list.bottom());
    // What fits best is on top again.
    person.driver.type_text("one");
    let (list, first) = (person.place(&LIST), person.option(0).expect("it is drawn"));
    assert!(first.top() >= list.top());
}

#[test]
fn a_popover_shows_anything_and_escape_closes_it() {
    struct Content;
    impl Render for Content {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().named(CONTENT).size_full()
        }
    }
    struct Page(Entity<Popover>);
    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let place = div().absolute().left(px(300.)).top(px(600.));
            place.size(px(28.)).child(self.0.clone())
        }
    }
    let made = Rc::new(RefCell::new(None));
    let heard = Rc::new(RefCell::new(Vec::new()));
    let (out, events) = (made.clone(), heard.clone());
    let mut driver = Driver::open(WINDOW, Preference::Auto, move |_, cx| {
        let area = size(px(560.), px(900.));
        let name = Name::new("models");
        let popover = cx.new(|cx| Popover::new(name, Opens::Above, area, |_, _| Content, cx));
        cx.subscribe(&popover, move |_: &mut Page, _, event: &PopoverEvent, _| {
            events.borrow_mut().push(*event);
        })
        .detach();
        out.replace(Some(popover.clone()));
        Page(popover)
    });
    let popover = made.take().expect("it was made");
    driver.update(|window, cx| popover.update(cx, |popover, cx| popover.open(window, cx)));
    let place = driver.find(&Name::new("models")).expect("it is there");
    // As much as there is room for.
    assert_eq!(place.size, size(px(560.), px(600. - 5. - 16.)));
    assert_eq!(
        driver.find(&CONTENT).map(|place| place.size.width),
        Some(px(558.))
    );
    driver.press("escape");
    assert!(driver.find(&CONTENT).is_none());
    assert_eq!(
        *heard.borrow(),
        [PopoverEvent::Opened, PopoverEvent::Closed]
    );
}
