//! What fills the window in front of the workspaces, and the sidebar over it on a phone.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{Pixels, Size, div, point, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::names::{self, Name, Named};
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));
const FRONT: Name = Name::new("front");
const SLOWLY: Duration = Duration::from_millis(60);
const ARRIVED: Duration = Duration::from_millis(220);

struct Front;

impl Render for Front {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        div().named(FRONT).size_full()
    }
}

fn open(size: Size<Pixels>, has_started: bool) -> Driver {
    Driver::open(size, Preference::Auto, move |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        if has_started {
            shell.start(cx);
        } else {
            shell.welcome(cx);
        }
        shell
    })
}

fn shell(
    driver: &mut Driver,
    change: impl FnOnce(&mut Shell, &mut gpui::Window, &mut Context<Shell>),
) {
    driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("a shell");
        shell.update(cx, |shell, cx| change(shell, window, cx));
    });
    driver.wait(ARRIVED);
}

fn show(driver: &mut Driver) {
    shell(driver, |shell, window, cx| {
        let front = cx.new(|_| Front).into();
        shell.show_in_front(front, window, cx);
    });
}

fn sidebar(driver: &mut Driver) -> Option<Pixels> {
    driver
        .find(&names::SIDEBAR)
        .map(|sidebar| sidebar.left().round())
}

#[test]
fn it_opens_below_the_sidebar_that_goes_away() {
    let mut driver = open(PHONE, true);
    shell(&mut driver, |shell, window, cx| {
        shell.toggle_sidebar(window, cx);
    });
    assert_eq!(sidebar(&mut driver), Some(px(0.)));
    show(&mut driver);
    assert!(driver.find(&FRONT).is_some());
    assert_eq!(sidebar(&mut driver), None);
}

#[test]
fn the_sidebar_comes_over_it_and_leaves_it_there() {
    let mut driver = open(PHONE, true);
    show(&mut driver);
    shell(&mut driver, Shell::go_to_list);
    assert_eq!(sidebar(&mut driver), Some(px(0.)));
    assert!(driver.find(&FRONT).is_some());
    shell(&mut driver, |shell, _, cx| shell.uncover(cx));
    assert_eq!(sidebar(&mut driver), None);
    assert!(driver.find(&FRONT).is_some());
}

#[test]
fn a_finger_pulls_the_sidebar_only_over_the_first_page() {
    let mut driver = open(PHONE, true);
    show(&mut driver);
    let left = point(px(10.), px(400.));
    driver.touch(left, &[(20., 0.); 14], SLOWLY);
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_eq!(sidebar(&mut driver), None);

    shell(&mut driver, |shell, _, cx| {
        shell.set_front_at_start(true, cx);
    });
    driver.touch(left, &[(20., 0.); 14], SLOWLY);
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_eq!(sidebar(&mut driver), Some(px(0.)));

    let right = point(px(300.), px(400.));
    driver.touch(right, &[(-20., 0.); 14], SLOWLY);
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_eq!(sidebar(&mut driver), None);
    assert!(driver.find(&FRONT).is_some());
}

#[test]
fn without_a_daemon_there_is_no_list_to_go_to() {
    let mut driver = open(PHONE, false);
    show(&mut driver);
    shell(&mut driver, Shell::go_to_list);
    assert!(driver.find(&FRONT).is_none());
    assert_eq!(sidebar(&mut driver), None);
}

#[test]
fn it_hides_the_sidebar_of_a_wide_window() {
    let mut driver = open(DESKTOP, true);
    assert_eq!(sidebar(&mut driver), Some(px(0.)));
    show(&mut driver);
    assert_eq!(sidebar(&mut driver), None);
    shell(&mut driver, Shell::leave_front);
    assert_eq!(sidebar(&mut driver), Some(px(0.)));
}
