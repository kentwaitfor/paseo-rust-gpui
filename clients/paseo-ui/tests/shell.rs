//! The shell, used without a window. Places are the original's, measured in its web app.

use std::time::Duration;

use gpui::{Bounds, Pixels, Size, point, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::names::{self, Name, STARTUP_SPLASH};
use paseo_ui::shell::Shell;
use paseo_ui::theme::{ActiveTheme, Preference, Scheme, ThemeName, prefer};

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));

/// As in a browser, where the original was measured.
fn started(size: Size<Pixels>) -> Driver {
    started_in(size, false)
}

fn started_in(size: Size<Pixels>, has_window_buttons: bool) -> Driver {
    Driver::open(size, Preference::Auto, move |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.leave_room_for_window_buttons(has_window_buttons, cx);
        shell.start(cx);
        shell
    })
}

fn place(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

/// All that are not where they should be. Half a point is lost on screens without fine pixels.
#[track_caller]
fn assert_places(driver: &mut Driver, places: &[(Name, [f32; 4])]) {
    let wrong: Vec<_> = places
        .iter()
        .filter_map(|(name, [x, y, width, height])| {
            let found = driver.find(name);
            let wanted = place(*x, *y, *width, *height);
            let near = |one: Pixels, two: Pixels| (one - two).abs() <= px(0.5);
            let fits = found.is_some_and(|found| {
                near(found.left(), wanted.left())
                    && near(found.top(), wanted.top())
                    && near(found.size.width, wanted.size.width)
                    && near(found.size.height, wanted.size.height)
            });
            (!fits).then(|| format!("{}: {found:?} instead of {wanted:?}", name.as_str()))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn it_starts_with_the_logo_over_the_whole_window() {
    let mut driver = Driver::open(PHONE, Preference::Auto, Shell::new);
    let whole = Bounds::new(point(px(0.), px(0.)), PHONE);
    assert_eq!(driver.find(&STARTUP_SPLASH), Some(whole));
    assert_eq!(driver.find(&names::COMPACT_SHELL), None);
    let heard = driver.heard(&STARTUP_SPLASH).unwrap();
    assert_eq!(
        (&*heard.role, heard.label.as_deref()),
        ("Image", Some("Paseo"))
    );

    driver.resize(DESKTOP);
    assert_eq!(driver.find(&STARTUP_SPLASH).unwrap().size, DESKTOP);
}

#[test]
fn it_shows_the_theme_that_the_user_prefers() {
    let mut driver = Driver::open(size(px(800.), px(600.)), Preference::Auto, Shell::new);
    let mut scheme = |preference| {
        driver.update(|window, cx| {
            prefer(preference, window, cx);
            cx.theme().scheme
        })
    };
    assert_eq!(scheme(Preference::Always(ThemeName::Zinc)), Scheme::Dark);
    assert_eq!(scheme(Preference::Auto), Scheme::Light);
}

#[test]
fn a_wide_window_has_the_sidebar_beside_the_main_area() {
    let mut driver = started(DESKTOP);
    assert_places(
        &mut driver,
        &[
            (names::WIDE_SHELL, [0., 0., 1200., 800.]),
            (names::SIDEBAR, [0., 0., 320., 800.]),
            (names::SIDEBAR_SEARCH, [256., 4.5, 26., 26.]),
            (names::SIDEBAR_NEW_WORKSPACE, [284., 4.5, 26., 26.]),
            (names::SIDEBAR_WORKSPACES, [0., 46., 319., 32.]),
            (names::SIDEBAR_DISPLAY, [283., 48., 28., 28.]),
            (names::SIDEBAR_FOOTER, [0., 718., 319., 82.]),
            (names::SIDEBAR_USAGE, [8., 725., 303., 28.]),
            (names::SIDEBAR_FOOTER_LINE, [0., 760., 319., 40.]),
            (names::SIDEBAR_ADD_PROJECT, [8., 766., 28., 28.]),
            (names::SIDEBAR_HOSTS, [36., 766., 28., 28.]),
            (names::SIDEBAR_SCHEDULES, [64., 766., 28., 28.]),
            (names::SIDEBAR_ARCHIVED, [92., 766., 28., 28.]),
            (names::SIDEBAR_HELP, [255., 766., 28., 28.]),
            (names::SIDEBAR_SETTINGS, [283., 766., 28., 28.]),
            (names::SIDEBAR_RESIZE_HANDLE, [314., 0., 5., 800.]),
            (names::HEADER, [320., 0., 880., 36.]),
        ],
    );
}

#[test]
fn a_button_and_a_key_close_and_open_the_sidebar() {
    let mut driver = started(DESKTOP);
    let button = |x| [(names::MENU_BUTTON, [x, 4.5, 26., 26.])];
    assert_places(&mut driver, &button(11.));
    let label = |driver: &mut Driver| driver.heard(&names::MENU_BUTTON).unwrap().label;
    assert_eq!(label(&mut driver).as_deref(), Some("Close menu"));

    driver.click(&names::MENU_BUTTON);
    assert_eq!(driver.find(&names::SIDEBAR), None);
    assert_places(&mut driver, &button(4.));
    assert_places(&mut driver, &[(names::HEADER, [0., 0., 1200., 36.])]);
    assert_eq!(label(&mut driver).as_deref(), Some("Open menu"));

    let mac = cfg!(target_os = "macos");
    driver.press(if mac { "cmd-b" } else { "ctrl-b" });
    assert_places(&mut driver, &[(names::SIDEBAR, [0., 0., 320., 800.])]);
}

/// These places are computed from the original's source, because its web app can't show them.
#[test]
fn everything_keeps_clear_of_the_window_buttons_of_macos() {
    let mut driver = started_in(DESKTOP, true);
    let button = [(names::MENU_BUTTON, [82., 5.5, 26., 26.])];
    assert_places(&mut driver, &button);
    driver.click(&names::MENU_BUTTON);
    assert_eq!(driver.find(&names::SIDEBAR), None);
    assert_places(&mut driver, &button);

    driver.resize(PHONE);
    assert_places(&mut driver, &[(names::MENU_BUTTON, [90., 14., 44., 44.])]);
    driver.click(&names::MENU_BUTTON);
    driver.wait(Duration::from_millis(220));
    assert_places(
        &mut driver,
        &[(names::SIDEBAR_TOP_CAPSULE, [246., 53., 128., 48.])],
    );
}

/// The original does the same with the same movements, and also starts only after 6 points.
#[test]
fn dragging_its_edge_makes_the_sidebar_wider_or_narrower() {
    let mut driver = started(DESKTOP);
    let mut width_after = |points| {
        driver.drag(&names::SIDEBAR_RESIZE_HANDLE, points);
        f32::from(driver.find(&names::SIDEBAR).unwrap().size.width)
    };
    assert_eq!(width_after(5), 320.);
    assert_eq!(width_after(100), 413.);
    assert_eq!(width_after(-400), 200.);
    assert_eq!(width_after(700), 600.);

    driver.resize(size(px(620.), px(800.)));
    let width = driver.find(&names::SIDEBAR).unwrap().size.width;
    assert_eq!(width, px(220.));
}

#[test]
fn on_a_phone_the_sidebar_slides_over_the_main_area() {
    let mut driver = started(PHONE);
    assert_places(
        &mut driver,
        &[
            (names::COMPACT_SHELL, [0., 0., 390., 844.]),
            (names::HEADER, [0., 0., 390., 64.]),
            (names::MENU_BUTTON, [12., 14., 44., 44.]),
        ],
    );
    assert_eq!(driver.find(&names::SIDEBAR), None);

    driver.click(&names::MENU_BUTTON);
    driver.wait(Duration::from_millis(110));
    let halfway = f32::from(driver.find(&names::SIDEBAR).unwrap().left());
    assert!((-80. ..-74.).contains(&halfway), "{halfway}");
    driver.wait(Duration::from_millis(110));
    assert_places(
        &mut driver,
        &[
            (names::SIDEBAR, [0., 0., 390., 844.]),
            (names::SIDEBAR_BACKDROP, [0., 0., 390., 844.]),
            (names::SIDEBAR_LOGO, [14.94, 21., 88.61, 22.]),
            (names::SIDEBAR_TOP_CAPSULE, [246., 8., 128., 48.]),
            (names::SIDEBAR_DISPLAY, [250., 12., 40., 40.]),
            (names::SIDEBAR_HOSTS, [290., 12., 40., 40.]),
            (names::SIDEBAR_CLOSE, [330., 12., 40., 40.]),
            (names::SIDEBAR_USAGE, [8., 62., 374., 44.]),
            (names::SIDEBAR_WORKSPACES, [0., 108., 390., 36.]),
            (names::SIDEBAR_FLOATING_BAR, [0., 736., 390., 108.]),
            (names::SIDEBAR_SEARCH, [20., 788., 40., 40.]),
            (names::SIDEBAR_SETTINGS, [60., 788., 40., 40.]),
            (names::SIDEBAR_MORE, [100., 788., 40., 40.]),
            (names::SIDEBAR_NEW_WORKSPACE, [326., 784., 48., 48.]),
        ],
    );

    driver.click(&names::SIDEBAR_CLOSE);
    driver.wait(Duration::from_millis(220));
    assert_eq!(driver.find(&names::SIDEBAR), None);
}

#[test]
fn a_sidebar_over_the_main_area_is_gone_after_the_window_was_wide() {
    let mut driver = started(PHONE);
    driver.click(&names::MENU_BUTTON);
    driver.resize(DESKTOP);
    assert_places(&mut driver, &[(names::SIDEBAR, [0., 0., 320., 800.])]);
    driver.resize(PHONE);
    assert_eq!(driver.find(&names::SIDEBAR), None);
}
