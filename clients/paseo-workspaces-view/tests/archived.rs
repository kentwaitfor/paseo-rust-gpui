//! The archived agents of a workspace in the menu of its header.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Window, div, px, size};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use paseo_ui::driver::Driver;
use paseo_ui::icon::Icon;
use paseo_ui::theme::Preference;
use paseo_workspaces_view::names::{self, archived_agent};
use paseo_workspaces_view::{Archived, ArchivedAgent, ArchivedEvent, HeaderView, SwitcherView};

struct Page(Entity<HeaderView>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_full().h(px(36.)).child(self.0.clone())
    }
}

struct Person {
    driver: Driver,
    header: Entity<HeaderView>,
    heard: Rc<RefCell<Vec<ArchivedEvent>>>,
}

fn now(_: &App) -> Zoned {
    let now = Timestamp::from_second(1_800_000_000).expect("a time");
    now.to_zoned(TimeZone::UTC)
}

fn agents(count: usize) -> Archived {
    let agent = |number: usize| ArchivedAgent {
        id: number.to_string(),
        title: (number != 2).then(|| format!("Agent {number}").into()),
        icon: Icon::Bot,
        archived_at: Timestamp::from_second(1_800_000_000 - 60 * number as i64).expect("a time"),
    };
    Archived::Agents((1..=count).map(agent).collect())
}

impl Person {
    fn new(archived: Option<Archived>) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::<RefCell<Vec<_>>>::default();
        let (out, events) = (made.clone(), heard.clone());
        let driver = Driver::open(size(px(1200.), px(800.)), Preference::Auto, move |_, cx| {
            let switcher = cx.new(SwitcherView::new);
            let header = cx.new(|cx| HeaderView::new(switcher, cx));
            cx.subscribe(&header, move |_: &mut Page, _, event: &ArchivedEvent, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
            out.replace(Some(header.clone()));
            Page(header)
        });
        let header = made.take().expect("it was made");
        let mut own = Self {
            driver,
            header,
            heard,
        };
        own.show(archived);
        own.driver.click(&names::HEADER_MENU_BUTTON);
        own
    }

    fn show(&mut self, archived: Option<Archived>) {
        let header = self.header.clone();
        self.driver.update(|_, cx| {
            header.update(cx, |header, cx| header.show_archived(archived, now, cx));
        });
    }

    fn go_to_them(&mut self) {
        self.driver.hover(&names::ARCHIVED_AGENTS);
        self.driver.wait(Duration::from_millis(200));
    }
}

#[test]
fn a_daemon_that_cannot_list_them_has_no_item() {
    let mut own = Person::new(None);
    assert!(own.driver.find(&names::COPY_FOLDER).is_some());
    assert!(own.driver.find(&names::ARCHIVED_AGENTS).is_none());
}

#[test]
fn the_last_five_are_to_see_and_can_be_opened() {
    let mut own = Person::new(Some(agents(6)));
    own.go_to_them();
    assert!(own.driver.find(&archived_agent("5")).is_some());
    assert!(own.driver.find(&archived_agent("6")).is_none());
    let untitled = own.driver.heard(&archived_agent("2")).expect("it is there");
    assert_eq!(untitled.label.as_deref(), Some("New session"));
    own.driver.click(&archived_agent("3"));
    assert_eq!(own.heard.take(), [ArchivedEvent::Open("3".into())]);
    assert!(own.driver.find(&names::ARCHIVED_AGENTS).is_none());

    own.driver.click(&names::HEADER_MENU_BUTTON);
    own.go_to_them();
    own.driver.click(&names::ALL_ARCHIVED);
    assert_eq!(own.heard.take(), [ArchivedEvent::All]);
}

#[test]
fn they_appear_while_the_menu_is_open() {
    let mut own = Person::new(Some(Archived::Loading));
    own.go_to_them();
    assert!(own.driver.find(&names::ALL_ARCHIVED).is_none());
    own.show(Some(agents(1)));
    assert!(own.driver.find(&archived_agent("1")).is_some());
    own.show(Some(agents(0)));
    assert!(own.driver.find(&names::ALL_ARCHIVED).is_none());
    assert!(own.driver.find(&names::ARCHIVED_AGENTS).is_some());
}
