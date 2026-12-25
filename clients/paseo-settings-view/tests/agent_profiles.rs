//! The page about the agent profiles of a host in the settings, used without a window. What the
//! page itself does has tests of its own.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::rc::Rc;
use std::time::Duration;

use gpui::{App as Cx, Pixels, Size, Task, px, size};
use paseo_composer::profiles::roster::Change;
use paseo_composer::{Available, Setup};
use paseo_profiles_view::{ProfileStore, names as profiles};
use paseo_protocol::AgentProfile;
use paseo_settings_view::{HostPage, Page, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::question::{NO, QUESTION, YES};
use paseo_ui::theme::Preference;
use sample::{App, shell};

const DESK: Size<Pixels> = size(px(1400.), px(900.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));

/// Never answers.
struct Silent;

impl ProfileStore for Silent {
    fn new_id(&self) -> String {
        "new".into()
    }

    fn change(&self, _: Change, cx: &Cx) -> Task<Result<bool, String>> {
        cx.spawn(async |_| std::future::pending().await)
    }

    fn options(&self, _: Setup, cx: &Cx) -> Task<Result<Available, String>> {
        cx.spawn(async |_| std::future::pending().await)
    }

    fn look_again(&self, _: &str, cx: &Cx) -> Task<Result<(), String>> {
        cx.spawn(async |_| std::future::pending().await)
    }
}

struct Person {
    driver: Driver,
    app: App,
}

impl Person {
    fn new(size: Size<Pixels>) -> Self {
        let mut own = None;
        let mut driver = Driver::open(size, Preference::Auto, |window, cx| {
            let (shell, app) = shell(window, cx);
            own = Some(app);
            shell
        });
        let app = own.expect("it was opened");
        let kept = serde_json::json!({ "id": "a", "name": "Fast", "provider": "echo" });
        let kept: AgentProfile = serde_json::from_value(kept).expect("a profile");
        driver.update(|_, cx| {
            let page = app.screen.read(cx).profiles();
            page.update(cx, |page, cx| {
                page.set_store(Some(Rc::new(Silent)), cx);
                page.set_profiles(Some(vec![kept]), cx);
            });
        });
        let mut this = Self { driver, app };
        this.click(&names::host_page(HostPage::AgentProfiles));
        this
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..40 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn writes(&mut self) {
        self.click(&profiles::press("a"));
        self.driver.click(&profiles::NAME);
        self.driver.type_text("!");
        self.settle();
    }
}

#[test]
fn another_page_opens_only_when_the_user_gives_up_what_was_written() {
    let mut person = Person::new(DESK);
    assert!(person.sees(&profiles::PAGE) && person.sees(&profiles::TITLE));
    person.writes();
    let projects = names::host_page(HostPage::Projects);
    person.click(&projects);
    person.click(&NO);
    assert!(person.sees(&profiles::DRAWER));
    person.click(&projects);
    person.click(&YES);
    assert!(!person.sees(&profiles::PAGE));
    person.click(&names::host_page(HostPage::AgentProfiles));
    assert!(person.sees(&profiles::row("a")) && !person.sees(&profiles::DRAWER));
}

#[test]
fn leaving_the_settings_asks_too() {
    let mut person = Person::new(DESK);
    person.writes();
    person.click(&names::BACK_TO_WORKSPACE);
    assert!(person.sees(&QUESTION) && person.app.left.get().is_none());
    person.click(&YES);
    assert!(person.app.left.get().is_some());
}

#[test]
fn a_search_does_not_stay_when_the_page_opens_again() {
    let mut person = Person::new(DESK);
    person.driver.click(&profiles::SEARCH);
    person.driver.type_text("nothing");
    person.settle();
    assert!(person.sees(&profiles::NO_MATCHES));
    person.click(&names::host_page(HostPage::Projects));
    person.click(&names::host_page(HostPage::AgentProfiles));
    assert!(person.sees(&profiles::row("a")));
}

#[test]
fn on_a_phone_the_button_that_adds_one_is_at_the_top() {
    let mut person = Person::new(PHONE);
    assert!(!person.sees(&profiles::TITLE));
    person.click(&profiles::ADD);
    assert!(person.sees(&profiles::SHEET));
    person.click(&profiles::CANCEL);
    person.click(&names::BACK);
    assert!(person.sees(&names::LIST) && !person.sees(&profiles::PAGE));
}

#[test]
fn a_host_that_is_gone_or_too_old_shows_no_profiles() {
    let mut person = Person::new(DESK);
    let screen = person.app.screen.clone();
    let mut old = sample::host(true);
    old.keeps_profiles = false;
    person.driver.update(|_, cx| {
        screen.update(cx, |screen, cx| screen.set_host(Some(old), cx));
    });
    assert!(person.sees(&profiles::UNAVAILABLE) && !person.sees(&profiles::ADD));
}

#[test]
fn the_page_can_be_opened_from_elsewhere() {
    let mut person = Person::new(DESK);
    let screen = person.app.screen.clone();
    person.driver.update(|window, cx| {
        screen.update(cx, |screen, cx| {
            screen.start_over(cx);
            screen.open(Page::Host(HostPage::AgentProfiles), cx);
        });
        let page = screen.read(cx).profiles();
        page.update(cx, |page, cx| page.edit("a", window, cx));
    });
    person.settle();
    assert!(person.sees(&profiles::DRAWER));
}
