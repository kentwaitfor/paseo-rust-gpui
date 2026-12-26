//! Uses a menu as a person would.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Context, Entity, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point,
    Size, Window, div, point, px, size,
};
use paseo_ui::driver::Driver;
use paseo_ui::menu::{BACK, Draw, Entry, Item, Menu, MenuEvent, Opens, Row};
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::Preference;

const WINDOW: Size<Pixels> = size(px(1000.), px(700.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const BUTTON: Name = Name::new("button");
const MENU: Name = Name::new("options");
const SHEET: Name = Name::new("options-sheet");
const SORT_MENU: Name = Name::new("options-sort");
const MORE_MENU: Name = Name::new("options-more");
const COPY: Name = Name::new("copy");
const PASTE: Name = Name::new("paste");
const WRAP: Name = Name::new("wrap");
const SORT: Name = Name::new("sort");
const MORE: Name = Name::new("more");
const BY_NAME: Name = Name::new("by-name");
const BY_AGE: Name = Name::new("by-age");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Copy,
    Paste,
    Wrap,
    ByName,
    ByAge,
    Rename,
}

fn entries() -> Vec<Entry<Action>> {
    let sort = vec![
        Item::new(BY_NAME, "Name", Action::ByName)
            .chosen(true)
            .into(),
        Item::new(BY_AGE, "Age", Action::ByAge).chosen(false).into(),
    ];
    let more = Item::new(Name::new("rename"), "Rename", Action::Rename);
    vec![
        Item::new(COPY, "Copy", Action::Copy).into(),
        Item::new(PASTE, "Paste", Action::Paste)
            .disabled(true)
            .into(),
        Entry::Separator,
        Item::new(WRAP, "Wrap lines", Action::Wrap)
            .chosen(false)
            .stays_open()
            .into(),
        Item::submenu(SORT, "Sort", sort).value("Name").into(),
        Item::submenu(MORE, "More", vec![more.into()])
            .only_by_press()
            .into(),
    ]
}

type Heard = Rc<RefCell<Vec<MenuEvent<Action>>>>;

struct Page {
    menu: Entity<Menu<Action>>,
    place: Point<Pixels>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (menu, by_right) = (self.menu.clone(), self.menu.clone());
        let button = div()
            .named(BUTTON)
            .absolute()
            .left(self.place.x)
            .top(self.place.y)
            .size(px(28.))
            .on_click(move |_, window, cx| {
                menu.update(cx, |menu, cx| menu.toggle(window, cx));
            })
            .child(self.menu.clone());
        div()
            .size_full()
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                by_right.update(cx, |menu, cx| menu.open_at(event.position, window, cx));
            })
            .child(button)
    }
}

struct Person {
    driver: Driver,
    menu: Entity<Menu<Action>>,
    heard: Heard,
}

impl Person {
    fn new(window: Size<Pixels>, opens: Opens, place: Point<Pixels>) -> Self {
        let (made, heard) = (Rc::new(RefCell::new(None)), Heard::default());
        let (out, events) = (made.clone(), heard.clone());
        let driver = Driver::open(window, Preference::Auto, move |_, cx| {
            let menu = cx.new(|cx| {
                let menu = Menu::new(MENU, opens, cx).width(px(200.));
                let mut menu = menu.sheet_on_phones(Some("Options".into()));
                menu.show(entries(), cx);
                menu
            });
            let hear = move |_: &mut Page, _, event: &MenuEvent<Action>, _: &mut Context<Page>| {
                events.borrow_mut().push(event.clone());
            };
            cx.subscribe(&menu, hear).detach();
            out.replace(Some(menu.clone()));
            Page { menu, place }
        });
        let menu = made.take().expect("it was made");
        Self {
            driver,
            menu,
            heard,
        }
    }

    /// With the menu open below its button.
    fn at_menu() -> Self {
        let mut person = Self::new(WINDOW, Opens::Below, point(px(100.), px(100.)));
        person.driver.click(&BUTTON);
        person
    }

    fn at_sheet() -> Self {
        let mut person = Self::new(PHONE, Opens::Below, point(px(100.), px(100.)));
        person.driver.click(&BUTTON);
        person.wait(1000);
        person
    }

    fn is_open(&mut self) -> bool {
        let menu = self.menu.clone();
        self.driver.update(|_, cx| menu.read(cx).is_open())
    }

    fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn wait(&mut self, time: u64) {
        self.driver.wait(Duration::from_millis(time));
    }

    fn chosen(&self) -> Vec<Action> {
        let heard = self.heard.borrow();
        let chosen = heard.iter().filter_map(|event| match event {
            MenuEvent::Chosen(action) => Some(*action),
            MenuEvent::Opened | MenuEvent::Closed => None,
        });
        chosen.collect()
    }

    fn click_right(&mut self, position: Point<Pixels>) {
        let button = MouseButton::Right;
        let click = move |window: &mut Window, cx: &mut App| {
            let down = MouseDownEvent {
                button,
                position,
                click_count: 1,
                ..MouseDownEvent::default()
            };
            let up = MouseUpEvent {
                button,
                position,
                click_count: 1,
                ..MouseUpEvent::default()
            };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        };
        self.driver.update(click);
    }
}

#[test]
fn a_click_chooses_after_it_has_closed() {
    let mut own = Person::at_menu();
    let menu = own.driver.find(&MENU).expect("the menu");
    assert_eq!(menu.origin, point(px(100.), px(132.)));
    assert_eq!(menu.size.width, px(200.));
    own.driver.click(&COPY);
    assert!(!own.is_open());
    assert!(!own.sees(&MENU));
    let expected = [
        MenuEvent::Opened,
        MenuEvent::Closed,
        MenuEvent::Chosen(Action::Copy),
    ];
    assert_eq!(*own.heard.borrow(), expected);
}

#[test]
fn what_is_disabled_does_nothing_and_what_is_a_switch_stays() {
    let mut own = Person::at_menu();
    own.driver.click(&PASTE);
    assert!(own.is_open() && own.chosen().is_empty());
    own.driver.click(&WRAP);
    own.driver.click(&WRAP);
    assert!(own.is_open());
    assert_eq!(own.chosen(), [Action::Wrap; 2]);
}

/// Paseo leaves the line around the menu out when it looks for the place.
#[test]
fn at_the_end_of_its_button_it_is_two_points_further() {
    let mut own = Person::new(WINDOW, Opens::BelowAtEnd, point(px(600.), px(100.)));
    own.driver.click(&BUTTON);
    let menu = own.driver.find(&MENU).expect("the menu");
    assert_eq!(menu.right(), px(630.));
}

#[test]
fn without_room_below_it_opens_above() {
    let mut own = Person::new(WINDOW, Opens::Below, point(px(100.), px(660.)));
    own.driver.click(&BUTTON);
    let menu = own.driver.find(&MENU).expect("the menu");
    assert_eq!(menu.bottom(), px(656.));
}

#[test]
fn the_mouse_opens_a_submenu_and_has_time_to_reach_it() {
    let mut own = Person::at_menu();
    own.driver.hover(&SORT);
    own.wait(80);
    assert!(!own.sees(&SORT_MENU), "too early");
    own.wait(20);
    let row = own.driver.find(&SORT).expect("the row");
    let submenu = own.driver.find(&SORT_MENU).expect("the submenu");
    assert_eq!(submenu.top(), row.top());
    own.driver.hover(&BY_AGE);
    own.wait(500);
    assert!(own.sees(&SORT_MENU), "a fast mouse is in it at once");

    own.driver.hover(&COPY);
    own.wait(200);
    assert!(own.sees(&SORT_MENU), "it waits");
    own.driver.hover(&BY_AGE);
    own.wait(500);
    assert!(own.sees(&SORT_MENU), "the mouse is in it");
    own.driver.hover(&COPY);
    own.wait(300);
    assert!(!own.sees(&SORT_MENU));
    assert!(own.is_open());

    own.driver.hover(&SORT);
    own.wait(100);
    own.driver.click(&BY_AGE);
    assert!(!own.is_open());
    assert_eq!(own.chosen(), [Action::ByAge]);
}

#[test]
fn a_submenu_to_write_in_ignores_where_the_mouse_is() {
    let mut own = Person::at_menu();
    own.driver.hover(&MORE);
    own.wait(500);
    assert!(!own.sees(&MORE_MENU));
    own.driver.click(&MORE);
    assert!(own.sees(&MORE_MENU));
    own.driver.hover(&COPY);
    own.wait(500);
    assert!(own.sees(&MORE_MENU));
}

#[test]
fn nothing_has_the_keyboard_after_a_right_click_beside_the_controls() {
    let mut own = Person::new(WINDOW, Opens::Below, point(px(100.), px(100.)));
    own.click_right(point(px(300.), px(300.)));
    assert!(own.driver.has_focus(&MENU));
    own.driver.press("escape");
    assert!(!own.is_open());
    assert!(own.driver.update(|window, cx| window.focused(cx).is_none()));
}

#[test]
fn the_keyboard_goes_round_and_into_a_submenu() {
    let mut own = Person::at_menu();
    assert!(own.driver.has_focus(&MENU));
    own.driver.press("enter");
    assert_eq!(own.chosen(), [Action::Copy], "it begins at the first");

    own.driver.click(&BUTTON);
    // Down passes over what is disabled, and up from the first goes to the last.
    own.driver.press("down space up up");
    assert_eq!(own.chosen(), [Action::Copy, Action::Wrap]);
    own.driver.press("up enter");
    assert!(own.sees(&SORT_MENU));
    own.driver.press("end enter");
    assert_eq!(own.chosen()[2..], [Action::ByAge]);

    own.driver.click(&BUTTON);
    own.driver.press("end enter escape");
    assert!(!own.is_open(), "escape closes all of them");
    assert_eq!(own.chosen().len(), 3);
}

#[test]
fn a_right_click_opens_it_there_and_another_one_closes_it() {
    let mut own = Person::new(WINDOW, Opens::Below, point(px(100.), px(100.)));
    own.click_right(point(px(400.), px(300.)));
    let menu = own.driver.find(&MENU).expect("the menu");
    assert_eq!(menu.left(), px(400.));
    assert_eq!(menu.top(), px(304.));
    own.click_right(point(px(800.), px(300.)));
    assert!(!own.is_open());
}

#[test]
fn what_changes_while_it_is_open_is_seen() {
    let mut own = Person::at_menu();
    own.driver.click(&SORT);
    assert!(own.sees(&SORT_MENU));
    let menu = own.menu.clone();
    own.driver.update(|_, cx| {
        menu.update(cx, |menu, cx| {
            menu.show(vec![Item::new(COPY, "Copy", Action::Copy).into()], cx);
        });
    });
    assert!(own.is_open() && own.sees(&COPY));
    assert!(!own.sees(&SORT_MENU), "what opened it is gone");
}

#[test]
fn a_row_can_have_buttons_of_its_own() {
    const INSIDE: Name = Name::new("inside");
    let mut own = Person::at_menu();
    let menu = own.menu.clone();
    let pressed = Rc::new(RefCell::new(0));
    let count = pressed.clone();
    let draw: Draw = Rc::new(move |_, _, _| {
        let count = count.clone();
        let button = div().named(INSIDE).size(px(20.)).on_click(move |_, _, cx| {
            cx.stop_propagation();
            *count.borrow_mut() += 1;
        });
        vec![button.into_any_element()]
    });
    own.driver.update(|_, cx| {
        menu.update(cx, |menu, cx| {
            let first = Row::new(COPY, "Copy", Action::Copy, draw.clone()).stays_open(true);
            let second = Row::new(WRAP, "Wrap", Action::Wrap, draw);
            menu.show(vec![Entry::Row(first), Entry::Row(second)], cx);
        });
    });
    own.driver.click(&COPY);
    assert!(own.is_open());
    own.driver.click(&WRAP);
    assert!(!own.is_open());
    assert_eq!(own.chosen(), [Action::Copy, Action::Wrap]);

    own.driver.click(&BUTTON);
    own.driver.click(&INSIDE);
    assert!(own.is_open());
    assert_eq!(*pressed.borrow(), 1);
    assert_eq!(own.chosen().len(), 2);
    own.driver.press("down enter");
    assert_eq!(own.chosen().len(), 3, "the keyboard reaches it");
}

#[test]
fn a_row_can_be_there_only_to_read() {
    let mut own = Person::at_menu();
    let menu = own.menu.clone();
    let draw: Draw = Rc::new(|_, _, _| vec![div().size(px(20.)).into_any_element()]);
    own.driver.update(|_, cx| {
        menu.update(cx, |menu, cx| {
            let first = Row::to_read(COPY, "Copy", draw.clone());
            let second = Row::new(WRAP, "Wrap", Action::Wrap, draw);
            menu.show(vec![Entry::Row(first), Entry::Row(second)], cx);
        });
    });
    own.driver.click(&COPY);
    assert!(own.is_open() && own.chosen().is_empty());
    own.driver.press("escape");
    own.driver.click(&BUTTON);
    own.driver.press("enter");
    assert_eq!(own.chosen(), [Action::Wrap], "the keyboard goes past it");
}

#[test]
fn on_a_phone_a_submenu_takes_the_place_of_the_menu() {
    let mut own = Person::at_sheet();
    let sheet = own.driver.find(&SHEET).expect("the sheet");
    assert_eq!((sheet.left(), sheet.right()), (px(0.), px(390.)));
    assert_eq!(sheet.bottom(), px(844.));
    own.driver.click(&SORT);
    assert!(own.sees(&BY_AGE) && !own.sees(&COPY));
    own.wait(1000);
    let submenu = own.driver.find(&SHEET).expect("the sheet");
    assert!(
        submenu.top() > sheet.top(),
        "it is only as high as it has to be"
    );
    own.driver.click(&BACK);
    assert!(own.sees(&COPY) && !own.sees(&BACK));
    own.wait(1000);
    own.driver.click(&SORT);
    own.driver.click(&BY_AGE);
    assert!(!own.is_open());
    assert_eq!(own.chosen(), [Action::ByAge]);
    own.wait(1000);
    assert!(!own.sees(&SHEET));
}
