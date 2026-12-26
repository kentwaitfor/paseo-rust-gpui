//! What the page "Notifications" says of the system of a desktop app. No real notice is shown.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::cell::RefCell;
use std::num::NonZeroUsize;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Entity, px, size};
use paseo_notifications::testing::FakeSystem;
use paseo_notifications::{NoticeId, Permission, Place, Shown, System};
use paseo_settings::{DESKTOP_SETTINGS, Desktop};
use paseo_settings_view::{AppPage, Notices, names};
use paseo_ui::driver::Driver;
use paseo_ui::storage::Storage;
use paseo_ui::theme::Preference;
use sample::{App, shell};

fn started() -> (Driver, App) {
    let mut own = None;
    let driver = Driver::open(
        size(px(1200.), px(1700.)),
        Preference::Auto,
        |window, cx| {
            let (shell, app) = shell(window, cx);
            own = Some(app);
            shell
        },
    );
    (driver, own.expect("it was opened"))
}

type Fake = Rc<RefCell<FakeSystem>>;

/// The system stays with the test, too.
struct Shared(Fake);

impl System for Shared {
    fn permission(&self) -> Permission {
        self.0.borrow().permission
    }

    fn ask(&mut self) {
        self.0.borrow_mut().ask();
    }

    fn show(&mut self, id: NoticeId, notice: Shown) {
        self.0.borrow_mut().show(id, notice);
    }

    fn bring_to_front(&mut self) -> bool {
        self.0.borrow_mut().bring_to_front()
    }

    fn count(&mut self, number: Option<NonZeroUsize>) {
        self.0.borrow_mut().count(number);
    }
}

/// On the page "Notifications" of a desktop app.
fn with_notices(permission: Permission) -> (Driver, App, Fake, Entity<Notices>) {
    let (mut driver, app) = started();
    let fake = Rc::new(RefCell::new(FakeSystem::new(permission)));
    let system: Box<dyn System> = Box::new(Shared(fake.clone()));
    let notices = driver.update(|_, cx| {
        let place = Place::Desktop { plays_sound: true };
        let notices = cx.new(|_| Notices::new(system, place));
        app.screen
            .update(cx, |screen, cx| screen.set_notices(notices.clone(), cx));
        notices
    });
    driver.click(&names::app_page(AppPage::Notifications));
    (driver, app, fake, notices)
}

#[test]
fn only_a_desktop_app_tells_of_its_system() {
    let (mut driver, _) = started();
    driver.click(&names::app_page(AppPage::Notifications));
    assert!(driver.find(&names::NOTIFICATIONS).is_some());
    assert!(driver.find(&names::PLAY_SOUND).is_none());
}

#[test]
fn a_try_goes_to_the_system_with_the_chosen_sound() {
    let (mut driver, app, fake, _) = with_notices(Permission::Granted);
    assert!(driver.find(&names::PERMISSION_GRANTED).is_some());
    assert!(driver.find(&names::ASK_FOR_PERMISSION).is_none());
    driver.click(&names::TRY_NOTICE);
    assert!(driver.find(&names::NOTICE_SENT).is_some());
    driver.click(&names::PLAY_SOUND);
    driver.click(&names::TRY_NOTICE);
    let silent: Vec<_> = fake
        .borrow()
        .shown
        .iter()
        .map(|own| own.1.is_silent)
        .collect();
    assert_eq!(silent, [false, true]);
    let kept = app.storage.read(DESKTOP_SETTINGS).expect("it was written");
    assert!(!Desktop::read(Some(&kept)).plays_sound());

    // The system took the permission back. As in Paseo, the page sees it with
    // the next look.
    fake.borrow_mut().permission = Permission::Denied;
    driver.click(&names::TRY_NOTICE);
    assert!(driver.find(&names::NOTICE_NOT_SENT).is_some());
    assert!(driver.find(&names::PERMISSION_GRANTED).is_some());
    driver.click(&names::LOOK_AT_PERMISSION);
    assert!(driver.find(&names::PERMISSION_GRANTED).is_none());
    assert!(
        driver
            .find(&names::text(Permission::Denied.describe()))
            .is_some()
    );
    driver.click(&names::app_page(AppPage::Appearance));
    driver.click(&names::app_page(AppPage::Notifications));
    assert!(driver.find(&names::NOTICE_NOT_SENT).is_none());
}

#[test]
fn the_person_is_asked_for_the_permission() {
    let (mut driver, _, fake, notices) = with_notices(Permission::Open);
    // The app itself asked as it started.
    assert_eq!(fake.borrow().asked, 1);
    driver.click(&names::TRY_NOTICE);
    assert!(fake.borrow().shown.is_empty());
    for _ in 0..2 {
        // The second press comes before the answer.
        driver.click(&names::ASK_FOR_PERMISSION);
    }
    assert_eq!(fake.borrow().asked, 2);
    fake.borrow_mut().permission = Permission::Granted;
    driver.update(|_, cx| {
        notices.update(cx, |notices, cx| {
            notices.answered(true);
            cx.notify();
        });
    });
    assert!(driver.find(&names::PERMISSION_GRANTED).is_some());
    driver.click(&names::TRY_NOTICE);
    assert_eq!(fake.borrow().shown.len(), 1);
}
