//! The page about the daemon of a host, used without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_settings::host::{Change, HostSettings, RESUME_PROMPT, Resume, Runtime};
use paseo_settings_view::{Host, HostPage, Page, Reach, Updates, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::pointer::Pointer;
use paseo_ui::question::{NO, YES};
use paseo_ui::theme::Preference;
use sample::{App, host, shell};

const WIDE: Size<Pixels> = size(px(1200.), px(1500.));
const ALL: &str = if cfg!(target_os = "macos") {
    "cmd-a"
} else {
    "ctrl-a"
};

struct Person {
    driver: Driver,
    app: App,
}

impl Person {
    fn new() -> Self {
        let mut own = None;
        let mut driver = Driver::open(WIDE, Preference::Auto, |window, cx| {
            let (shell, app) = shell(window, cx);
            own = Some(app);
            shell
        });
        let app = own.expect("it was opened");
        driver.update(|_, cx| {
            app.screen.update(cx, |screen, cx| {
                screen.open(Page::Host(HostPage::Daemon), cx);
            });
        });
        Self { driver, app }
    }

    fn with_host(&mut self, host: Host) {
        let screen = self.app.screen.clone();
        self.driver.update(|_, cx| {
            screen.update(cx, |screen, cx| screen.set_host(Some(host), cx));
        });
    }

    fn told(&mut self, runtime: Runtime) {
        let screen = self.app.screen.clone();
        let settings = HostSettings {
            runtime,
            ..HostSettings::default()
        };
        self.driver.update(|_, cx| {
            screen.update(cx, |screen, cx| screen.set_host_settings(settings, cx));
        });
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(400));
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn write(&mut self, text: &str) {
        self.click(&names::RESUME_PROMPT);
        self.driver.press(ALL);
        self.driver.type_text(text);
    }

    fn changes(&self) -> Vec<Change> {
        self.app.settings.changes.take()
    }

    fn restarts(&self) -> Vec<bool> {
        self.app.settings.restarts.take()
    }
}

#[test]
fn the_switches_change_what_the_daemon_does_with_its_agents() {
    let mut person = Person::new();
    person.click(&names::RESUME_SWITCH);
    person.click(&names::RELEASE_SWITCH);
    let changes = person.changes();
    assert_eq!(changes, [Change::Resume(false), Change::ReleaseIdle(false)]);
}

#[test]
fn a_change_that_fails_says_why_in_its_row() {
    let mut person = Person::new();
    person.app.settings.refusal.set(Some("The disk is full"));
    person.click(&names::RELEASE_SWITCH);
    let why = names::text("The disk is full");
    assert!(person.has(&why));
    person.click(&names::RELEASE_SWITCH);
    assert!(!person.has(&why));
}

#[test]
fn a_daemon_shows_only_what_it_can() {
    let mut person = Person::new();
    person.told(Runtime {
        resume: None,
        releases_idle: Some(false),
    });
    assert!(!person.has(&names::RESUME_ROW));
    person.click(&names::RELEASE_SWITCH);
    assert_eq!(person.changes(), [Change::ReleaseIdle(true)]);
    person.told(Runtime::default());
    assert!(!person.has(&names::RELEASE_ROW));
    assert!(person.has(&names::RESTART_CARD));
}

#[test]
fn the_prompt_is_only_for_agents_that_go_on() {
    let mut person = Person::new();
    person.told(Runtime {
        resume: Some(Resume {
            is_on: false,
            prompt: RESUME_PROMPT.into(),
        }),
        releases_idle: None,
    });
    person.click(&names::EDIT_RESUME);
    assert!(!person.has(&names::RESUME_PROMPT));
}

#[test]
fn a_new_prompt_is_saved() {
    let mut person = Person::new();
    person.click(&names::EDIT_RESUME);
    // Nothing is new.
    person.click(&names::SAVE_RESUME);
    assert_eq!(person.changes(), []);
    person.write("Go on with it.");
    person.click(&names::SAVE_RESUME);
    let prompt = "Go on with it.".to_owned();
    assert_eq!(person.changes(), [Change::ResumePrompt(prompt)]);
    assert!(!person.has(&names::RESUME_PROMPT));
}

#[test]
fn an_empty_prompt_is_not_saved() {
    let mut person = Person::new();
    person.click(&names::EDIT_RESUME);
    person.write(" ");
    person.click(&names::SAVE_RESUME);
    assert_eq!(person.changes(), []);
    assert!(person.has(&names::RESUME_PROMPT));
}

#[test]
fn a_prompt_that_was_not_saved_stays_open() {
    let mut person = Person::new();
    person.click(&names::EDIT_RESUME);
    person.write("Go on.");
    person.app.settings.refusal.set(Some("The disk is full"));
    person.click(&names::SAVE_RESUME);
    assert!(person.has(&names::RESUME_PROBLEM));
    person.click(&names::CANCEL_RESUME);
    assert!(!person.has(&names::RESUME_PROMPT));
}

#[test]
fn a_restart_asks_first() {
    let mut person = Person::new();
    person.click(&names::RESTART_DAEMON);
    person.click(&NO);
    assert!(person.restarts().is_empty());
    person.click(&names::RESTART_DAEMON);
    person.click(&YES);
    person.click(&names::RESTART_AND_CLOSE);
    person.click(&YES);
    assert_eq!(person.restarts(), [false, true]);
    assert!(!person.has(&names::RESTART_PROBLEM));
}

#[test]
fn a_restart_that_fails_says_why_until_the_page_is_left() {
    let mut person = Person::new();
    person
        .app
        .settings
        .refusal
        .set(Some("It did not come back"));
    person.click(&names::RESTART_DAEMON);
    person.click(&YES);
    assert!(person.has(&names::RESTART_PROBLEM));
    person.click(&names::host_page(HostPage::Terminals));
    person.click(&names::host_page(HostPage::Daemon));
    assert!(!person.has(&names::RESTART_PROBLEM));
}

#[test]
fn a_host_that_is_away_can_not_be_restarted() {
    let mut person = Person::new();
    person.with_host(Host {
        reach: Reach::Offline,
        keeps_terminals: false,
        ..host(true)
    });
    assert!(!person.has(&names::RESTART_AND_CLOSE));
    assert!(!person.has(&names::RELEASE_ROW));
    person.click(&names::RESTART_DAEMON);
    assert!(!person.has(&YES));
}

#[test]
fn a_daemon_of_another_version_can_be_updated() {
    let mut person = Person::new();
    assert!(!person.has(&names::UPDATE_CARD));
    let older = |updates| Host {
        updates,
        ..host(true)
    };
    person.with_host(older(Updates::ByDesktopApp));
    person.click(&names::UPDATE_DAEMON);
    assert!(!person.has(&YES));

    person.with_host(older(Updates::ByItself));
    person.app.settings.refusal.set(Some("npm is missing"));
    person.click(&names::UPDATE_DAEMON);
    person.click(&YES);
    assert!(person.has(&names::UPDATE_PROBLEM));
    person.click(&names::UPDATE_DAEMON);
    person.click(&YES);
    assert!(!person.has(&names::UPDATE_PROBLEM));
    // It has the version of the app now, and the page still says so.
    person.with_host(host(true));
    assert!(person.has(&names::UPDATE_DONE));
}

#[test]
fn a_finger_opens_what_explains_a_row() {
    let mut person = Person::new();
    let button = Name::of(names::RELEASE_ROW.as_str(), "info");
    let tip = Name::of(button.as_str(), "tooltip");
    person.driver.update(|_, cx| cx.set_global(Pointer::Finger));
    // So low that the page has more than what can be seen.
    person.driver.resize(size(px(1200.), px(480.)));
    person.click(&button);
    assert!(person.has(&tip));
    person.click(&button);
    assert!(person.has(&tip));
    // It does not go with the page.
    person.driver.scroll(&names::RELEASE_ROW, 40.);
    person.driver.wait(Duration::from_millis(400));
    assert!(!person.has(&tip));

    person.click(&button);
    assert!(person.has(&tip));
    person.click(&names::RESUME_ROW);
    assert!(!person.has(&tip));
}
