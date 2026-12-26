//! What stays and what starts over while somebody goes through the settings, used without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_settings_view::{AppPage, HostPage, Leave, Page, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use sample::{App, known, shell};

const LOW: Size<Pixels> = size(px(1000.), px(500.));
const HIGH: Size<Pixels> = size(px(1000.), px(1100.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));

/// The first of the list.
fn general() -> Name {
    names::app_page(AppPage::General)
}

fn open(window: Size<Pixels>, page: Option<Page>) -> (Driver, App) {
    let mut own = None;
    let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
        let (shell, app) = shell(window, cx);
        own = Some(app);
        shell
    });
    let app = own.expect("it was opened");
    if let Some(page) = page {
        driver.update(|_, cx| app.screen.update(cx, |screen, cx| screen.open(page, cx)));
    }
    (driver, app)
}

fn click(driver: &mut Driver, name: &Name) {
    driver.click(name);
    driver.wait(Duration::from_millis(400));
}

fn top(driver: &mut Driver, name: &Name) -> Pixels {
    driver.find(name).expect("it is there").top()
}

#[test]
fn the_list_starts_at_the_top_after_a_resize_and_at_each_visit() {
    let (mut driver, app) = open(LOW, None);
    let start = top(&mut driver, &general());
    driver.scroll(&names::LIST_BODY, 300.);
    assert!(top(&mut driver, &general()) < start);
    driver.resize(HIGH);
    driver.wait(Duration::from_millis(400));
    assert_eq!(top(&mut driver, &general()), start, "all of it fits");
    driver.resize(LOW);
    click(&mut driver, &names::app_page(AppPage::Appearance));
    assert_eq!(top(&mut driver, &general()), start);
    driver.scroll(&names::LIST_BODY, 300.);
    assert!(top(&mut driver, &general()) < start);
    driver.update(|_, cx| app.screen.update(cx, |screen, cx| screen.start_over(cx)));
    driver.wait(Duration::from_millis(400));
    assert_eq!(top(&mut driver, &general()), start);
}

#[test]
fn the_list_and_the_page_scroll_apart() {
    let (mut driver, _) = open(LOW, Some(Page::App(AppPage::Appearance)));
    let title = names::DETAIL_TITLE;
    let starts = (top(&mut driver, &general()), top(&mut driver, &title));
    driver.scroll(&names::LIST_BODY, 200.);
    let list = top(&mut driver, &general());
    assert!(list < starts.0);
    assert_eq!(top(&mut driver, &title), starts.1);
    driver.scroll(&names::DETAIL_BODY, 200.);
    assert!(top(&mut driver, &title) < starts.1);
    assert_eq!(top(&mut driver, &general()), list);
    // Another page begins at its top, and the list stays.
    click(&mut driver, &names::host_page(HostPage::Workspaces));
    assert_eq!(top(&mut driver, &title), starts.1);
    assert_eq!(top(&mut driver, &general()), list);
}

#[test]
fn a_phone_goes_from_the_list_to_a_page_and_back() {
    let (mut driver, app) = open(PHONE, None);
    for page in [
        names::app_page(AppPage::Appearance),
        names::host_page(HostPage::Providers),
    ] {
        click(&mut driver, &page);
        assert!(driver.find(&page).is_none(), "{}", page.as_str());
        click(&mut driver, &names::BACK);
        assert!(driver.find(&page).is_some(), "{}", page.as_str());
        assert_eq!(app.left.get(), None);
    }
    click(&mut driver, &names::BACK);
    assert_eq!(app.left.get(), Some(Leave::ToList));
}

#[test]
fn a_wide_window_goes_back_to_the_workspace() {
    let (mut driver, app) = open(HIGH, None);
    click(&mut driver, &names::BACK_TO_WORKSPACE);
    assert_eq!(app.left.get(), Some(Leave::ToWorkspace));
}

#[test]
fn a_page_stays_open_while_the_window_changes() {
    let (mut driver, _) = open(PHONE, Some(Page::App(AppPage::Appearance)));
    assert!(driver.find(&general()).is_none());
    driver.resize(HIGH);
    driver.wait(Duration::from_millis(400));
    assert!(driver.find(&general()).is_some(), "the list is beside it");
    assert!(driver.find(&names::select("syntax")).is_some());
    driver.resize(PHONE);
    driver.wait(Duration::from_millis(400));
    assert!(driver.find(&general()).is_none());
    assert!(driver.find(&names::select("syntax")).is_some());
}

#[test]
fn the_page_of_one_host_does_not_stay_for_the_next_visit() {
    let (mut driver, app) = open(HIGH, Some(Page::App(AppPage::Hosts)));
    click(&mut driver, &names::known_host(known()[0].id.as_str()));
    assert!(driver.find(&names::HOST_PAGE).is_some());
    driver.update(|_, cx| app.screen.update(cx, |screen, cx| screen.start_over(cx)));
    click(&mut driver, &names::app_page(AppPage::Hosts));
    assert!(driver.find(&names::HOST_PAGE).is_none());
}
