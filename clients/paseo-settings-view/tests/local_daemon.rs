//! The daemon of the desktop app in the settings, used without a window and with a made-up daemon.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_settings::{DESKTOP_SETTINGS, Desktop};
use paseo_settings_view::{
    AppPage, Host, HostChange, HostPage, LocalHost, NoStart, Page, Updates, names,
};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::question::{NO, QUESTION, YES};
use paseo_ui::storage::Storage;
use paseo_ui::theme::Preference;
use paseo_ui::toast::TOAST;
use sample::local::{Did, Fake};
use sample::{App, known, shell};

const WIDE: Size<Pixels> = size(px(1200.), px(1500.));

struct Person {
    driver: Driver,
    app: App,
    daemon: Rc<Fake>,
    changes: Rc<RefCell<Vec<HostChange>>>,
}

impl Person {
    fn new(daemon: Rc<Fake>, host: LocalHost, page: Page) -> Self {
        let mut own = None;
        let changes = Rc::<RefCell<Vec<HostChange>>>::default();
        let mut driver = Driver::open(WIDE, Preference::Auto, |window, cx| {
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
        let local = daemon.clone();
        driver.update(|_, cx| {
            app.screen.update(cx, |screen, cx| {
                let shown = Host {
                    updates: Updates::ByItself,
                    ..sample::host(true)
                };
                screen.set_host(Some(shown), cx);
                screen.set_local_daemon(Some(local), host, cx);
                screen.open(page, cx);
            });
        });
        driver.wait(Duration::from_millis(100));
        Self {
            driver,
            app,
            daemon,
            changes,
        }
    }

    fn at_daemon(is_own: bool) -> Self {
        let daemon = Fake::new(is_own);
        let host = LocalHost::Is(daemon.host.clone());
        Self::new(daemon, host, Page::Host(HostPage::Daemon))
    }

    fn at_hosts(host: LocalHost) -> Self {
        Self::new(Fake::new(true), host, Page::App(AppPage::Hosts))
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(400));
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn kept(&self) -> (bool, bool) {
        let kept = self.app.storage.read(DESKTOP_SETTINGS);
        let kept = Desktop::read(kept.as_deref());
        (kept.manages_daemon(), kept.keeps_daemon())
    }

    fn did(&self) -> Vec<Did> {
        self.daemon.did.take()
    }

    fn toast(&mut self) -> Option<String> {
        self.driver.heard(&TOAST).and_then(|toast| toast.label)
    }

    fn copied(&mut self) -> Option<String> {
        let clipboard = self.driver.update(|_, cx| cx.read_from_clipboard());
        clipboard?.text()
    }
}

#[test]
fn only_the_host_of_the_app_has_it() {
    let mut person = Person::at_daemon(true);
    assert!(person.has(&names::LOCAL_DAEMON));
    assert!(!person.has(&names::UPDATE_CARD));
    assert!(!person.has(&names::DAEMON_VERSION_WARNING));

    let daemon = Fake::new(true);
    let other = LocalHost::Is(known()[1].id.clone());
    let mut person = Person::new(daemon, other, Page::Host(HostPage::Daemon));
    assert!(!person.has(&names::LOCAL_DAEMON));
    assert!(person.has(&names::UPDATE_CARD));
}

#[test]
fn another_version_is_told() {
    let daemon = Fake::new(true);
    daemon.found.borrow_mut().version = Some("0.1.0".into());
    let host = LocalHost::Is(daemon.host.clone());
    let mut person = Person::new(daemon, host, Page::Host(HostPage::Daemon));
    assert!(person.has(&names::DAEMON_VERSION_WARNING));
}

#[test]
fn it_goes_on_after_the_app_only_if_somebody_wants_that() {
    let mut person = Person::at_daemon(true);
    person.click(&names::KEEP_DAEMON);
    assert_eq!(person.kept(), (true, true));
    person.click(&names::KEEP_DAEMON);
    assert_eq!(person.kept(), (true, false));
    assert!(person.did().is_empty());
}

#[test]
fn pausing_stops_what_the_app_started_and_turning_on_starts_it() {
    let mut person = Person::at_daemon(true);
    person.click(&names::MANAGE_DAEMON);
    person.click(&NO);
    assert_eq!((person.kept(), person.did()), ((true, false), vec![]));

    person.click(&names::MANAGE_DAEMON);
    person.click(&YES);
    assert_eq!(person.kept(), (false, false));
    assert_eq!(person.did(), [Did::Stop]);
    assert!(!person.has(&names::STOP_DAEMON));

    person.click(&names::MANAGE_DAEMON);
    assert!(!person.has(&QUESTION));
    assert_eq!(person.kept(), (true, false));
    assert_eq!(person.did(), [Did::Start]);
    assert!(person.changes.take().is_empty());
}

#[test]
fn pausing_leaves_the_daemon_of_somebody_else_alone() {
    let mut person = Person::at_daemon(false);
    person.click(&names::MANAGE_DAEMON);
    person.click(&YES);
    assert_eq!((person.kept(), person.did()), ((false, false), vec![]));
    assert!(person.has(&names::STOP_DAEMON));
}

#[test]
fn a_pause_is_kept_even_if_the_daemon_goes_on() {
    let mut person = Person::at_daemon(true);
    person.daemon.fails.set(true);
    person.click(&names::MANAGE_DAEMON);
    person.click(&YES);
    assert_eq!(person.kept(), (false, false));
    let said = person.toast().expect("a toast");
    assert!(said.contains("could not stop the daemon"), "{said}");
}

#[test]
fn a_failed_start_is_told() {
    for (why, words) in [
        (NoStart::NotStarted, "Unable to update"),
        (NoStart::NotKept, "could not save the localhost connection"),
    ] {
        let mut person = Person::at_hosts(LocalHost::None);
        person.daemon.start_fails.set(Some(why));
        person.click(&names::HOSTS_ENABLE_DAEMON);
        let said = person.toast().expect("a toast");
        assert!(said.contains(words), "{said}");
        assert!(person.changes.take().is_empty());
        assert!(person.has(&names::HOSTS_CARD));
    }
}

#[test]
fn stopping_names_the_very_process() {
    let mut person = Person::at_daemon(false);
    let process = person.daemon.found.borrow().process.clone().unwrap();
    person.click(&names::STOP_DAEMON);
    assert!(person.did().is_empty());
    person.click(&YES);
    assert_eq!(person.did(), [Did::StopSeen(process)]);
    assert_eq!(person.kept(), (true, false));
    assert!(!person.has(&names::STOP_DAEMON));
}

#[test]
fn the_log_and_the_status_open() {
    let mut person = Person::at_daemon(true);
    person.click(&names::COPY_LOG_PATH);
    assert_eq!(person.copied().as_deref(), Some("/made/up/daemon.log"));
    person.click(&names::OPEN_DAEMON_LOG);
    assert!(person.has(&names::DAEMON_LOG_SHEET));
    let lines = person.driver.find(&names::PRINTED).expect("the log");
    assert_eq!(lines.size.height, px(36.));
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(400));

    person.click(&names::VIEW_DAEMON_STATUS);
    person.click(&names::COPY_STATUS);
    let status = "Failed to fetch daemon status: no such program";
    assert_eq!(person.copied().as_deref(), Some(status));
    person.click(&names::CLOSE_STATUS);
    assert!(!person.has(&names::DAEMON_STATUS_SHEET));
}

#[test]
fn it_can_be_turned_on_if_no_host_is_it() {
    let id = known()[0].id.clone();
    for host in [LocalHost::Unknown, LocalHost::Is(id.clone())] {
        assert!(!Person::at_hosts(host).has(&names::HOSTS_ENABLE_DAEMON));
    }
    let mut person = Person::at_hosts(LocalHost::None);
    person.click(&names::HOSTS_ENABLE_DAEMON);
    assert_eq!(person.did(), [Did::Start]);
    assert_eq!(person.changes.take(), [HostChange::Show(id)]);
    assert!(!person.has(&names::HOSTS_CARD));
}

#[test]
fn its_host_goes_only_after_it_stopped() {
    let id = known()[0].id.clone();
    let mut person = Person::at_hosts(LocalHost::Is(id.clone()));
    person.click(&names::known_host(id.as_str()));
    person.daemon.fails.set(true);
    person.click(&names::REMOVE_HOST);
    person.click(&names::REMOVE_HOST_CONFIRM);
    assert_eq!(
        (person.kept(), person.did()),
        ((true, false), vec![Did::Stop])
    );
    assert!(person.changes.take().is_empty());
    assert!(
        person.has(&names::REMOVE_HOST_CONFIRM),
        "it can be tried again"
    );

    person.daemon.fails.set(false);
    person.click(&names::REMOVE_HOST_CONFIRM);
    assert_eq!(
        (person.kept(), person.did()),
        ((false, false), vec![Did::Stop])
    );
    assert_eq!(person.changes.take(), [HostChange::Remove(id)]);
    assert!(person.has(&names::HOSTS_CARD));
}
