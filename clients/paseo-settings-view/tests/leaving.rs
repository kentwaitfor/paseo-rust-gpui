//! How the settings are left with the keyboard, used without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_settings_view::{AppPage, HostPage, Page, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use sample::{App, known, shell};

const WIDE: Size<Pixels> = size(px(1200.), px(900.));
/// The whole page is to see.
const HIGH: Size<Pixels> = size(px(1200.), px(2000.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));

fn open(window: Size<Pixels>, page: Page) -> (Driver, App) {
    let mut own = None;
    let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
        let (shell, app) = shell(window, cx);
        own = Some(app);
        shell
    });
    let app = own.expect("it was opened");
    driver.update(|_, cx| app.screen.update(cx, |screen, cx| screen.open(page, cx)));
    (driver, app)
}

fn click(driver: &mut Driver, name: &Name) {
    driver.click(name);
    driver.wait(Duration::from_millis(400));
}

fn escape(driver: &mut Driver) {
    driver.press("escape");
    driver.wait(Duration::from_millis(400));
}

#[test]
fn escape_closes_a_menu_before_it_leaves() {
    let (mut driver, app) = open(HIGH, Page::App(AppPage::Appearance));
    click(&mut driver, &names::select("syntax"));
    let answer = names::answer("github");
    assert!(driver.find(&answer).is_some());
    escape(&mut driver);
    assert!(driver.find(&answer).is_none());
    assert_eq!(app.left.get(), None);
    escape(&mut driver);
    assert!(app.left.get().is_some());
}

#[test]
fn escape_closes_a_sheet_before_it_leaves() {
    let (mut driver, app) = open(WIDE, Page::App(AppPage::Hosts));
    click(&mut driver, &names::known_host(known()[0].id.as_str()));
    click(&mut driver, &names::RENAME_HOST);
    assert!(driver.find(&names::RENAME_HOST_SHEET).is_some());
    escape(&mut driver);
    assert!(driver.find(&names::RENAME_HOST_SHEET).is_none());
    assert_eq!(app.left.get(), None);
    escape(&mut driver);
    assert!(app.left.get().is_some());
}

#[test]
fn escape_does_not_leave_a_narrow_window() {
    let (mut driver, app) = open(PHONE, Page::Host(HostPage::Daemon));
    escape(&mut driver);
    escape(&mut driver);
    assert_eq!(app.left.get(), None);
}
