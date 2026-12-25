//! Uses the page of a new tab as a person would.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, div, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use paseo_workspaces_view::names::{self, new_tab_row};
use paseo_workspaces_view::{NewTab, NewTabView, NewTabs, TerminalProfile};

const WIDE: Size<Pixels> = size(px(1200.), px(800.));

struct Page(Entity<NewTabView>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

struct Person {
    driver: Driver,
    heard: Rc<RefCell<Vec<NewTab>>>,
}

fn offer(profiles: &[&str]) -> NewTabs {
    let profile = |name: &&str| TerminalProfile {
        id: (*name).into(),
        name: (*name).into(),
        icon: None,
    };
    NewTabs {
        profiles: profiles.iter().map(profile).collect(),
        is_making_terminal: false,
    }
}

impl Person {
    fn new(size: Size<Pixels>, offer: NewTabs) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::<RefCell<Vec<_>>>::default();
        let (out, events) = (made.clone(), Rc::clone(&heard));
        let mut driver = Driver::open(size, Preference::Auto, move |_, cx| {
            let view = cx.new(NewTabView::new);
            view.update(cx, |view, cx| view.offer(&offer, cx));
            cx.subscribe(&view, move |_: &mut Page, _, event: &NewTab, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
            out.replace(Some(view.clone()));
            Page(view)
        });
        let view: Entity<NewTabView> = made.take().expect("it was made");
        driver.update(|window, cx| view.update(cx, |view, cx| view.focus(window, cx)));
        Self { driver, heard }
    }

    fn has_focus(&mut self, row: &str) -> bool {
        self.driver.has_focus(&row_of(row))
    }
}

fn row_of(id: &str) -> Name {
    match id {
        "terminal" => new_tab_row(id),
        profile => new_tab_row(format_args!("terminal-profile:{profile}")),
    }
}

#[test]
fn the_list_stands_in_the_middle_and_scrolls_if_it_has_to() {
    let mut own = Person::new(WIDE, offer(&["htop", "top"]));
    let list = own.driver.find(&names::NEW_TAB_LIST).unwrap();
    assert_eq!((list.left(), list.top()), (px(410.), px(24. + 64.)));
    assert_eq!(list.size, size(px(380.), px(44. + 32. + 20. + 2. * 48.)));
    let mut low = Person::new(size(px(300.), px(280.)), offer(&["htop", "top"]));
    let list = low.driver.find(&names::NEW_TAB_LIST).unwrap();
    assert_eq!((list.left(), list.top()), (px(24.), px(24. + 20.)));
    assert_eq!(list.size.width, px(252.));
}

#[test]
fn arrows_go_around_the_rows() {
    let mut own = Person::new(WIDE, offer(&["htop", "top"]));
    assert!(own.has_focus("terminal"));
    for (key, row) in [
        ("down", "htop"),
        ("down", "top"),
        ("down", "terminal"),
        ("up", "top"),
    ] {
        own.driver.press(key);
        assert!(own.has_focus(row), "{key} to {row}");
    }
    own.driver.press("enter");
    assert_eq!(*own.heard.borrow(), [NewTab::Profile("top".into())]);
    // A press beside the rows goes back to the first one.
    own.driver.click_at(gpui::point(px(5.), px(5.)));
    assert!(own.has_focus("terminal"));
}

#[test]
fn a_press_says_what_the_tab_becomes() {
    let mut own = Person::new(WIDE, offer(&["htop"]));
    own.driver.click(&row_of("terminal"));
    own.driver.click(&row_of("htop"));
    let both = [NewTab::Terminal, NewTab::Profile("htop".into())];
    assert_eq!(*own.heard.borrow(), both);
}

#[test]
fn nothing_starts_while_another_terminal_does() {
    let is_making_terminal = true;
    let mut own = Person::new(
        WIDE,
        NewTabs {
            is_making_terminal,
            ..offer(&["htop"])
        },
    );
    own.driver.click(&row_of("terminal"));
    own.driver.press("enter");
    assert!(own.heard.borrow().is_empty());
}
