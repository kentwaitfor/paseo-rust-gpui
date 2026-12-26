//! The pages of the hosts, used without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_hosts::{Badge, Color, Look, Machine};
use paseo_settings_view::{AppPage, HostChange, Page, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use sample::{App, known, shell};

const WIDE: Size<Pixels> = size(px(1200.), px(900.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));

struct Person {
    driver: Driver,
    app: App,
    changes: Rc<RefCell<Vec<HostChange>>>,
}

impl Person {
    fn at_hosts(window: Size<Pixels>) -> Self {
        let mut own = None;
        let changes = Rc::<RefCell<Vec<HostChange>>>::default();
        let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
            let (shell, app) = shell(window, cx);
            let heard = changes.clone();
            cx.subscribe(&app.screen, move |_, _, change: &HostChange, _| {
                heard.borrow_mut().push(change.clone());
            })
            .detach();
            own = Some(app);
            shell
        });
        let app = own.expect("it was opened");
        driver.update(|_, cx| {
            app.screen
                .update(cx, |screen, cx| screen.open(Page::App(AppPage::Hosts), cx));
        });
        Self {
            driver,
            app,
            changes,
        }
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(400));
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn take(&mut self) -> Vec<HostChange> {
        self.changes.take()
    }
}

#[test]
fn a_host_opens_its_page_and_leads_back() {
    let id = &known()[0].id;
    for (window, back) in [(WIDE, names::HOST_BACK), (PHONE, names::BACK)] {
        let mut person = Person::at_hosts(window);
        assert!(person.has(&names::HOSTS_CARD));
        person.click(&names::known_host(id.as_str()));
        assert!(person.has(&names::HOST_PAGE));
        assert!(!person.has(&names::HOSTS_CARD));
        assert!(!person.has(&names::DETAIL_TITLE), "it has its own title");
        person.click(&back);
        assert!(person.has(&names::HOSTS_CARD));
        assert!(person.app.left.get().is_none());
    }
}

#[test]
fn a_host_gets_another_look() {
    let id = known()[0].id.clone();
    let mut person = Person::at_hosts(WIDE);
    person.click(&names::known_host(id.as_str()));
    for (menu, answer, look) in [
        (
            names::HOST_LOOK_ICON,
            "laptop",
            Look::Machine(Some(Machine::Laptop)),
        ),
        (names::HOST_LOOK_ICON, "auto", Look::Machine(None)),
        (names::HOST_LOOK_COLOR, "Teal", Look::Color(Color::Teal)),
        (
            names::HOST_LOOK_BADGE,
            "Icon only",
            Look::Badge(Badge::Icon),
        ),
    ] {
        person.click(&menu);
        person.click(&names::answer(answer));
        assert_eq!(person.take(), [HostChange::Look(id.clone(), look)]);
    }
}

#[test]
fn a_host_is_renamed() {
    let id = known()[0].id.clone();
    let mut person = Person::at_hosts(WIDE);
    person.click(&names::known_host(id.as_str()));
    person.click(&names::RENAME_HOST);
    person.driver.press("secondary-a");
    person.driver.type_text("Box");
    person.click(&Name::of("host-page-rename-modal", "submit"));
    assert_eq!(person.take(), [HostChange::Rename(id, "Box".into())]);
    assert!(!person.has(&names::RENAME_HOST_SHEET));
}

#[test]
fn what_goes_is_asked_about_first() {
    let host = known()[0].clone();
    let mut person = Person::at_hosts(WIDE);
    person.click(&names::known_host(host.id.as_str()));
    person.click(&names::remove_route(1));
    person.click(&names::REMOVE_CANCEL);
    assert!(person.take().is_empty());

    person.click(&names::remove_route(1));
    person.click(&names::REMOVE_ROUTE_CONFIRM);
    let way = host.ways[1].connection.clone();
    assert_eq!(person.take(), [HostChange::RemoveWay(host.id.clone(), way)]);
    assert!(person.has(&names::HOST_PAGE));

    person.click(&names::REMOVE_HOST);
    person.click(&names::REMOVE_HOST_CONFIRM);
    assert_eq!(person.take(), [HostChange::Remove(host.id)]);
    assert!(person.has(&names::HOSTS_CARD), "back at the list");
}

#[test]
fn a_host_or_a_way_is_added() {
    let mut person = Person::at_hosts(WIDE);
    person.click(&names::HOSTS_ADD);
    person.click(&names::known_host(known()[0].id.as_str()));
    person.click(&names::ADD_ROUTE);
    assert_eq!(person.take(), [HostChange::Add, HostChange::Add]);
}

#[test]
fn a_new_host_shows_its_page() {
    let id = &known()[0].id;
    for (window, back) in [(WIDE, names::HOST_BACK), (PHONE, names::BACK)] {
        let mut person = Person::at_hosts(window);
        let screen = person.app.screen.clone();
        // It can also be added from the list beside another page.
        person.driver.update(|_, cx| {
            screen.update(cx, |screen, cx| {
                screen.open(Page::App(AppPage::Appearance), cx);
                screen.show_host(id.clone(), cx);
            });
        });
        assert!(person.has(&names::HOST_PAGE));
        person.click(&back);
        assert!(person.has(&names::HOSTS_CARD));
    }
}
