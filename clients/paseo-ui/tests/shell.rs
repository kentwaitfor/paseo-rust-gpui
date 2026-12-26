//! The shell, used without a window. Places are the original's, measured in its web app.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyView, Bounds, Context, Pixels, Size, Window, div, point, px, size};
use paseo_ui::activity::Active;
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::names::{self, Name, Named, STARTUP_SPLASH};
use paseo_ui::pointer::Pointer;
use paseo_ui::scroller;
use paseo_ui::shell::{Asked, Explorer, ExplorerMoved, Screen, Shell, covered_end_of_list};
use paseo_ui::theme::{ActiveTheme, Preference, Scheme, ThemeName, prefer};
use paseo_ui::window_buttons::WindowButtons;

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));

/// As in a browser, where the original was measured.
fn started(size: Size<Pixels>) -> Driver {
    started_in(size, WindowButtons::Outside)
}

fn started_in(size: Size<Pixels>, buttons: WindowButtons) -> Driver {
    Driver::open(size, Preference::Auto, move |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(buttons, cx);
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
fn without_its_row_the_usage_is_a_button_of_the_footer() {
    let open = |size| {
        Driver::open(size, Preference::Auto, |window, cx| {
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.show_usage(false, cx);
            shell.start(cx);
            shell
        })
    };
    let mut wide = open(DESKTOP);
    assert_eq!(wide.find(&names::SIDEBAR_USAGE), None);
    assert_places(
        &mut wide,
        &[
            (names::SIDEBAR_FOOTER, [0., 759., 319., 41.]),
            (names::SIDEBAR_ADD_PROJECT, [8., 766., 28., 28.]),
            (names::SIDEBAR_USAGE_ICON, [36., 766., 28., 28.]),
            (names::SIDEBAR_HOSTS, [64., 766., 28., 28.]),
            (names::SIDEBAR_SETTINGS, [283., 766., 28., 28.]),
        ],
    );
    let mut phone = open(PHONE);
    phone.click(&names::MENU_BUTTON);
    phone.wait(ARRIVED);
    assert_eq!(phone.find(&names::SIDEBAR_USAGE), None);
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
    let mut driver = started_in(DESKTOP, WindowButtons::System);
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
    // No line below the header moves it up.
    let button = driver.find(&names::MENU_BUTTON).unwrap();
    assert_eq!(button.top(), px(14.));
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

/// Only the height and the side where a tooltip starts, because its width depends on the font.
#[test]
fn a_tooltip_names_a_button_after_the_mouse_rested_on_it() {
    let mut driver = started(DESKTOP);
    let (delay, fade) = (Duration::from_millis(300), Duration::from_millis(80));
    let tooltips = [
        (names::SIDEBAR_SEARCH, "top", 38.5, 28.),
        (names::SIDEBAR_NEW_WORKSPACE, "top", 38.5, 28.),
        (names::SIDEBAR_DISPLAY, "top", 84., 26.5),
        (names::SIDEBAR_ADD_PROJECT, "bottom", 758., 28.),
        (names::SIDEBAR_HOSTS, "bottom", 758., 26.5),
        (names::SIDEBAR_SCHEDULES, "bottom", 758., 26.5),
        (names::SIDEBAR_ARCHIVED, "bottom", 758., 26.5),
        (names::SIDEBAR_HELP, "bottom", 758., 26.5),
        (names::SIDEBAR_SETTINGS, "bottom", 758., 28.),
    ];
    for (button, edge, at, height) in tooltips {
        let tooltip = Name::of(button.as_str(), "tooltip");
        driver.hover(&button);
        driver.wait(delay - Duration::from_millis(1));
        assert_eq!(driver.find(&tooltip), None, "{button:?} is too early");
        driver.wait(Duration::from_millis(1));
        let place = driver.find(&tooltip).unwrap();
        let found = if edge == "top" {
            place.top()
        } else {
            place.bottom()
        };
        assert!((found - px(at)).abs() <= px(0.5), "{button:?} at {found:?}");
        assert_eq!(place.size.height, px(height), "{button:?}");
        let beside = place.center().x - driver.find(&button).unwrap().center().x;
        assert!(
            place.left() == px(8.) || beside.abs() <= px(0.5),
            "{button:?}"
        );

        driver.move_mouse(point(px(700.), px(400.)));
        assert!(driver.find(&tooltip).is_some(), "{button:?} fades");
        driver.wait(fade);
        assert_eq!(driver.find(&tooltip), None, "{button:?} stays");
    }
}

#[test]
fn a_press_takes_the_tooltip_away() {
    let mut driver = started_in(DESKTOP, WindowButtons::System);
    let tooltip = Name::of(names::MENU_BUTTON.as_str(), "tooltip");
    driver.hover(&names::MENU_BUTTON);
    // This one comes at once, and at the right.
    let left = driver.find(&tooltip).unwrap().left();
    assert!((left - px(116.)).abs() <= px(0.5), "{left:?}");
    driver.click(&names::MENU_BUTTON);
    driver.wait(Duration::from_millis(80));
    assert_eq!(driver.find(&tooltip), None);

    // Leaving before it comes keeps it away.
    driver.click(&names::MENU_BUTTON);
    driver.hover(&names::SIDEBAR_SEARCH);
    driver.wait(Duration::from_millis(100));
    driver.move_mouse(point(px(700.), px(400.)));
    driver.wait(Duration::from_secs(1));
    let tooltip = Name::of(names::SIDEBAR_SEARCH.as_str(), "tooltip");
    assert_eq!(driver.find(&tooltip), None);
}

#[test]
fn the_keyboard_goes_from_button_to_button() {
    let mut driver = started(DESKTOP);
    // The original also stops at the title of the list, which can't be folded here yet.
    let order = [
        names::MENU_BUTTON,
        names::SIDEBAR_SEARCH,
        names::SIDEBAR_NEW_WORKSPACE,
        names::SIDEBAR_DISPLAY,
        names::SIDEBAR_USAGE,
        names::SIDEBAR_ADD_PROJECT,
        names::SIDEBAR_HOSTS,
        names::SIDEBAR_SCHEDULES,
        names::SIDEBAR_ARCHIVED,
        names::SIDEBAR_HELP,
        names::SIDEBAR_SETTINGS,
    ];
    let mut before = None;
    for button in order {
        driver.press("tab");
        assert!(driver.has_focus(&button), "{button:?} has no focus");
        let tooltip = Name::of(button.as_str(), "tooltip");
        let has_tooltip = button != names::SIDEBAR_USAGE;
        assert_eq!(driver.find(&tooltip).is_some(), has_tooltip, "{button:?}");
        driver.wait(Duration::from_millis(80));
        if let Some(before) = before.replace(tooltip) {
            assert_eq!(driver.find(&before), None);
        }
    }
    // The edge of the sidebar comes last, and then the first button again.
    driver.press("tab tab");
    assert!(driver.has_focus(&names::MENU_BUTTON));
    driver.press("shift-tab shift-tab");
    assert!(driver.has_focus(&names::SIDEBAR_SETTINGS));

    driver.press("tab tab enter");
    assert_eq!(driver.find(&names::SIDEBAR), None);
    // Its button is gone, but the keys still work.
    driver.press(if cfg!(target_os = "macos") {
        "cmd-b"
    } else {
        "ctrl-b"
    });
    assert!(driver.find(&names::SIDEBAR).is_some());
}

/// Where the left side of the sidebar is, if it shows.
fn sidebar_at(driver: &mut Driver) -> Option<f32> {
    let sidebar = driver.find(&names::SIDEBAR)?;
    Some(f32::from(sidebar.left()).round())
}

const SLOWLY: Duration = Duration::from_millis(60);
const ARRIVED: Duration = Duration::from_millis(220);

#[test]
fn a_finger_pulls_the_sidebar_in_and_pushes_it_out() {
    let mut driver = started(PHONE);
    let left = point(px(10.), px(400.));

    driver.touch(left, &[(20., 0.); 10], SLOWLY);
    assert_eq!(sidebar_at(&mut driver), Some(-210.));
    driver.wait(Duration::from_secs(1));
    assert_eq!(sidebar_at(&mut driver), Some(-210.), "the finger holds it");
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_eq!(sidebar_at(&mut driver), Some(0.));

    // Not far enough, so it comes back.
    let right = point(px(300.), px(400.));
    driver.touch(right, &[(-20., 0.); 6], SLOWLY);
    assert_eq!(sidebar_at(&mut driver), Some(-100.));
    driver.wait(SLOWLY);
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_eq!(sidebar_at(&mut driver), Some(0.));

    driver.touch(right, &[(-20., 0.); 10], SLOWLY);
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_eq!(sidebar_at(&mut driver), None);
}

#[test]
fn only_a_swipe_to_the_side_moves_the_sidebar() {
    let mut driver = started(PHONE);
    let left = point(px(10.), px(400.));
    driver.touch(left, &[(0., 12.), (30., 0.), (60., 0.)], SLOWLY);
    assert_eq!(sidebar_at(&mut driver), None);
    driver.lift(false);
    driver.touch(point(px(200.), px(400.)), &[(-20., 0.); 5], SLOWLY);
    assert_eq!(sidebar_at(&mut driver), None);
    driver.lift(false);
}

#[test]
fn a_tap_right_after_a_swipe_counts() {
    let mut driver = started(PHONE);
    let left = point(px(10.), px(400.));
    driver.touch(left, &[(20., 0.); 10], SLOWLY);
    driver.lift(false);
    driver.wait(ARRIVED);
    let close = driver.find(&names::SIDEBAR_CLOSE).unwrap().center();
    driver.touch(close, &[], SLOWLY);
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_eq!(sidebar_at(&mut driver), None);
}

#[test]
fn a_finger_that_is_taken_away_changes_nothing() {
    let mut driver = started(PHONE);
    let left = point(px(10.), px(400.));
    driver.touch(left, &[(20., 0.); 12], SLOWLY);
    driver.lift(true);
    driver.wait(ARRIVED);
    assert_eq!(sidebar_at(&mut driver), None);

    // A new size of the window does so at once.
    driver.touch(left, &[(20., 0.); 12], SLOWLY);
    driver.resize(size(px(400.), px(844.)));
    assert_eq!(sidebar_at(&mut driver), None);
}

#[test]
fn a_finger_leaves_the_sidebar_beside_the_main_area_alone() {
    let mut driver = started(DESKTOP);
    let before = driver.find(&names::SIDEBAR);
    driver.touch(point(px(300.), px(400.)), &[(-20., 0.); 10], SLOWLY);
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_eq!(driver.find(&names::SIDEBAR), before);
}

#[test]
fn a_touch_screen_needs_no_button_to_close_the_sidebar() {
    let device = Device {
        pointer: Pointer::Finger,
        ..Device::forgetful()
    };
    let mut driver = Driver::open_on(device, PHONE, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        shell.start(cx);
        shell
    });
    driver.touch(point(px(10.), px(400.)), &[(20., 0.); 10], SLOWLY);
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_eq!(sidebar_at(&mut driver), Some(0.));
    assert_eq!(driver.find(&names::SIDEBAR_CLOSE), None);
    assert_places(
        &mut driver,
        &[(names::SIDEBAR_TOP_CAPSULE, [286., 8., 88., 48.])],
    );
}

/// Something as large as its place.
struct Filling(Name);

impl Render for Filling {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().named(self.0.clone()).size_full()
    }
}

const BODY: Name = Name::new("body");
const TITLE: Name = Name::new("title");
const LIST: Name = Name::new("list");

fn filled(size: Size<Pixels>) -> Driver {
    Driver::open(size, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        let screen = Screen {
            header: Some(cx.new(|_| Filling(TITLE)).into()),
            actions: None,
            body: cx.new(|_| Filling(BODY)).into(),
        };
        shell.show(screen, cx);
        shell.list_workspaces(cx.new(|_| Filling(LIST)).into(), cx);
        shell.start(cx);
        shell
    })
}

#[test]
fn the_screen_and_the_list_of_workspaces_get_the_rest_of_the_window() {
    let mut wide = filled(DESKTOP);
    assert_places(
        &mut wide,
        &[
            (BODY, [320., 36., 880., 764.]),
            (TITLE, [332., 0., 856., 35.]),
        ],
    );
    let footer = wide.find(&names::SIDEBAR_FOOTER).unwrap();
    let list = wide.find(&LIST).unwrap();
    assert_eq!((list.top(), list.bottom()), (px(36.), footer.top()));
    assert_eq!(wide.update(|window, _| covered_end_of_list(window)), px(0.));

    let mut phone = filled(PHONE);
    assert_places(
        &mut phone,
        &[(BODY, [0., 64., 390., 780.]), (TITLE, [64., 8., 314., 56.])],
    );
    phone.click(&names::MENU_BUTTON);
    phone.wait(ARRIVED);
    assert_places(&mut phone, &[(LIST, [0., 0., 390., 844.])]);
    let covered = phone.update(|window, _| covered_end_of_list(window));
    let bar = phone.find(&names::SIDEBAR_FLOATING_BAR).unwrap();
    assert_eq!(covered, bar.size.height);
}

/// A list with the shell's part first, and more rows than there is room for.
struct Scrolling(AnyView);

impl Render for Scrolling {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("scrolling")
            .size_full()
            .overflow_y_scroll()
            .child(self.0.clone())
            .child(div().named(LIST).h(px(2000.)))
    }
}

#[test]
fn on_a_phone_the_logo_and_the_usage_scroll_away_with_the_list() {
    let open = |size| {
        Driver::open(size, Preference::Auto, |window, cx| {
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            let top = Shell::top_of_list(cx);
            shell.list_workspaces(cx.new(|_| Scrolling(top)).into(), cx);
            shell.start(cx);
            shell
        })
    };
    let mut phone = open(PHONE);
    phone.click(&names::MENU_BUTTON);
    phone.wait(ARRIVED);
    // As without a list, and the rows start where the title did.
    let mut bare = started(PHONE);
    bare.click(&names::MENU_BUTTON);
    bare.wait(ARRIVED);
    let parts = [names::SIDEBAR_TOP_CAPSULE, names::SIDEBAR_USAGE];
    let before = parts.clone().map(|part| phone.find(&part).unwrap());
    assert_eq!(before, parts.clone().map(|part| bare.find(&part).unwrap()));
    let title = bare.find(&names::SIDEBAR_WORKSPACES).unwrap();
    assert_eq!(phone.find(&LIST).unwrap().top(), title.top());

    phone.touch(point(px(200.), px(500.)), &[(0., -10.); 4], SLOWLY);
    phone.lift(false);
    let moved = phone.find(&LIST).unwrap().top() - title.top();
    assert!(moved < px(-20.), "{moved:?}");
    for (part, before) in parts.iter().zip(before) {
        assert_eq!(phone.find(part).unwrap().top(), before.top() + moved);
    }

    let mut wide = open(DESKTOP);
    assert_eq!(wide.find(&LIST).unwrap().top(), px(36.));
    assert_eq!(wide.find(&names::SIDEBAR_TOP_CAPSULE), None);
}

#[test]
fn the_next_start_has_the_sidebar_as_it_was() {
    let device = Device::forgetful();
    let start = || {
        Driver::open_on(device.clone(), DESKTOP, Preference::Auto, |window, cx| {
            let mut shell = Shell::new(window, cx);
            shell.start(cx);
            shell
        })
    };
    let mut first = start();
    first.drag(&names::SIDEBAR_RESIZE_HANDLE, 57);
    let left = first.find(&names::SIDEBAR).unwrap();
    assert_eq!(left.size.width, px(370.));
    let mut second = start();
    assert_eq!(second.find(&names::SIDEBAR), Some(left));
    second.press(if cfg!(target_os = "macos") {
        "cmd-b"
    } else {
        "ctrl-b"
    });
    let mut third = start();
    assert_eq!(third.find(&names::SIDEBAR), None);
}

#[test]
fn on_linux_the_app_draws_the_buttons_of_the_window() {
    let mut driver = started_in(DESKTOP, WindowButtons::Drawn);
    assert_places(
        &mut driver,
        &[
            (names::WINDOW_BUTTONS, [1092., 0., 108., 35.]),
            (names::WINDOW_MINIMIZE, [1092., 0., 36., 35.]),
            (names::WINDOW_MAXIMIZE, [1128., 0., 36., 35.]),
            (names::WINDOW_CLOSE, [1164., 0., 36., 35.]),
        ],
    );
    let heard = driver.heard(&names::WINDOW_CLOSE).unwrap();
    assert_eq!(heard.label.as_deref(), Some("Close window"));

    // On a narrow window the sidebar starts below them.
    let mut narrow = started_in(PHONE, WindowButtons::Drawn);
    narrow.click(&names::MENU_BUTTON);
    narrow.wait(ARRIVED);
    assert_places(
        &mut narrow,
        &[(names::SIDEBAR_TOP_CAPSULE, [246., 44., 128., 48.])],
    );
}

fn welcomed(size: Size<Pixels>) -> Driver {
    Driver::open(size, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        shell.welcome(cx);
        shell
    })
}

/// The app for the desktop has one more way to connect than the web page, whose places these are.
/// It moves the first half as much as it moves the rest the other way.
const ONE_MORE: f32 = if cfg!(target_family = "wasm") {
    0.
} else {
    64.
};

#[test]
fn without_a_daemon_there_are_the_ways_to_connect() {
    let up = ONE_MORE / 2.;
    let mut wide = welcomed(DESKTOP);
    assert_places(
        &mut wide,
        &[
            (names::WELCOME, [0., 0., 1200., 800.]),
            (names::WELCOME_DIRECT, [390., 387.5 - up, 420., 52.]),
            (names::WELCOME_SSH, [390., 451.5 - up, 420., 52.]),
            (names::WELCOME_PASTE, [390., 451.5 + up, 420., 52.]),
        ],
    );
    let settings = wide.find(&names::WELCOME_SETTINGS).unwrap();
    assert_eq!(settings.top(), px(527.5 + up));
    assert_eq!(settings.size.height, px(32.));

    let mut phone = welcomed(PHONE);
    assert_places(
        &mut phone,
        &[
            (names::WELCOME_DIRECT, [24., 403.5 - up, 342., 52.]),
            (names::WELCOME_PASTE, [24., 467.5 + up, 342., 52.]),
        ],
    );
    let settings = phone.find(&names::WELCOME_SETTINGS).unwrap();
    assert_eq!(settings.top(), px(543.5 + up));
    assert_eq!(settings.size.height, px(44.));

    // Without room it starts at the top and scrolls.
    let mut short = welcomed(size(px(600.), px(380.)));
    assert_places(
        &mut short,
        &[(names::WELCOME_DIRECT, [90., 209., 420., 52.])],
    );
}

#[test]
fn the_welcome_asks_for_the_way_that_was_pressed() {
    let mut welcomed = None;
    let mut driver = Driver::open(DESKTOP, Preference::Auto, |window, cx| {
        welcomed = Some(cx.entity());
        let mut shell = Shell::new(window, cx);
        shell.welcome(cx);
        shell
    });
    let asked = Rc::new(RefCell::new(vec![]));
    let heard = asked.clone();
    let shell = welcomed.unwrap();
    driver.update(|_, cx| {
        cx.subscribe(&shell, move |_, what: &Asked, _| {
            heard.borrow_mut().push(*what);
        })
        .detach();
    });
    for name in [
        names::WELCOME_PASTE,
        names::WELCOME_SSH,
        names::WELCOME_DIRECT,
        names::WELCOME_SETTINGS,
    ] {
        driver.click(&name);
    }
    let expected = [
        Asked::PairingLink,
        Asked::RemoteSsh,
        Asked::DirectConnection,
        Asked::OpenSettings,
    ];
    assert_eq!(*asked.borrow(), expected);
}

#[test]
fn the_welcome_gives_way_and_does_not_come_back() {
    let mut driver = Driver::open(DESKTOP, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.welcome(cx);
        shell.start(cx);
        shell.welcome(cx);
        shell
    });
    assert_eq!(driver.find(&names::WELCOME), None);
    assert!(driver.find(&names::SIDEBAR).is_some());
}

/// As wide as its place, with something that scrolls sideways in its upper half.
struct SidewaysBody;

impl Render for SidewaysBody {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(scroller::sideways(div().w_full().h(px(300.))))
    }
}

fn scrolling(phone_app: bool) -> Driver {
    Driver::open(PHONE, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        shell.let_scrollers_keep_fingers(phone_app);
        let body = cx.new(|_| SidewaysBody).into();
        shell.show(
            Screen {
                header: None,
                actions: None,
                body,
            },
            cx,
        );
        shell.start(cx);
        shell
    })
}

#[test]
fn what_scrolls_sideways_keeps_its_fingers_in_the_app_for_phones() {
    let (on_it, below_it) = (point(px(10.), px(200.)), point(px(10.), px(600.)));
    let mut phone = scrolling(true);
    phone.touch(on_it, &[(20., 0.); 10], SLOWLY);
    phone.lift(false);
    phone.wait(ARRIVED);
    assert_eq!(sidebar_at(&mut phone), None);
    // Each finger is asked anew.
    phone.touch(below_it, &[(20., 0.); 10], SLOWLY);
    assert_eq!(sidebar_at(&mut phone), Some(-210.));

    let mut page = scrolling(false);
    page.touch(on_it, &[(20., 0.); 10], SLOWLY);
    assert_eq!(sidebar_at(&mut page), Some(-210.));
}

const FILES: Name = Name::new("files");
const FILE_TABS: Name = Name::new("file-tabs");

type Moves = Rc<RefCell<Vec<ExplorerMoved>>>;

/// A workspace whose explorer the user left open or closed.
fn exploring(size: Size<Pixels>, buttons: WindowButtons, is_open: bool) -> (Driver, Moves) {
    let moves = Moves::default();
    let heard = Rc::clone(&moves);
    let driver = Driver::open(size, Preference::Auto, move |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(buttons, cx);
        let screen = Screen {
            header: Some(cx.new(|_| Filling(TITLE)).into()),
            actions: None,
            body: cx.new(|_| Filling(BODY)).into(),
        };
        shell.show(screen, cx);
        let explorer = Explorer {
            tabs: cx.new(|_| Filling(FILE_TABS)).into(),
            body: cx.new(|_| Filling(FILES)).into(),
            is_open,
            width: 320.,
        };
        shell.show_explorer(Some(explorer), cx);
        let own = cx.entity();
        cx.subscribe(&own, move |_, _, moved: &ExplorerMoved, _| {
            heard.borrow_mut().push(*moved);
        })
        .detach();
        shell.start(cx);
        shell
    });
    (driver, moves)
}

#[test]
fn a_button_and_a_key_open_and_close_the_explorer() {
    let (mut driver, moves) = exploring(DESKTOP, WindowButtons::Outside, false);
    assert_eq!(driver.find(&names::EXPLORER), None);
    let button = (names::EXPLORER_TOGGLE, [1170., 4.5, 26., 26.]);
    assert_places(&mut driver, &[button]);
    let label = |driver: &mut Driver| driver.heard(&names::EXPLORER_TOGGLE).unwrap().label;
    assert_eq!(label(&mut driver).as_deref(), Some("Open Explorer sidebar"));

    driver.click(&names::EXPLORER_TOGGLE);
    assert_places(
        &mut driver,
        &[
            (names::EXPLORER, [880., 0., 320., 800.]),
            (FILE_TABS, [880., 0., 320., 36.]),
            (FILES, [880., 36., 320., 764.]),
            (BODY, [320., 36., 560., 764.]),
            (names::EXPLORER_TOGGLE, [850., 4.5, 26., 26.]),
        ],
    );
    assert_eq!(
        label(&mut driver).as_deref(),
        Some("Close Explorer sidebar")
    );
    driver.press(if cfg!(target_os = "macos") {
        "cmd-e"
    } else {
        "ctrl-e"
    });
    assert_eq!(driver.find(&names::EXPLORER), None);
    let expected = [ExplorerMoved::Open(true), ExplorerMoved::Open(false)];
    assert_eq!(*moves.borrow(), expected);
}

#[test]
fn one_key_closes_both_sidebars_and_opens_them_again() {
    let (mut driver, _) = exploring(DESKTOP, WindowButtons::Outside, false);
    let shows = |driver: &mut Driver| {
        [names::SIDEBAR, names::EXPLORER].map(|name| driver.find(&name).is_some())
    };
    let keys = if cfg!(target_os = "macos") {
        "cmd-."
    } else {
        "ctrl-."
    };
    for expected in [[false, false], [true, true], [false, false]] {
        driver.press(keys);
        assert_eq!(shows(&mut driver), expected);
    }
}

#[test]
fn the_explorers_button_stays_in_the_corner_on_macos() {
    let (mut driver, _) = exploring(DESKTOP, WindowButtons::System, false);
    let button = [(names::EXPLORER_TOGGLE, [1170., 4.5, 26., 26.])];
    assert_places(&mut driver, &button);
    driver.click(&names::EXPLORER_TOGGLE);
    assert_places(&mut driver, &button);
    assert_places(&mut driver, &[(FILE_TABS, [880., 0., 290., 36.])]);
}

#[test]
fn the_tabs_of_the_explorer_keep_clear_of_drawn_window_buttons() {
    let (mut driver, _) = exploring(DESKTOP, WindowButtons::Drawn, true);
    assert_places(&mut driver, &[(FILE_TABS, [880., 0., 212., 36.])]);
}

#[test]
fn dragging_its_edge_makes_the_explorer_wider_or_narrower() {
    let (mut driver, moves) = exploring(DESKTOP, WindowButtons::Outside, true);
    let mut drag = |points| {
        driver.drag(&names::EXPLORER_RESIZE_HANDLE, points);
        f32::from(driver.find(&names::EXPLORER).unwrap().size.width)
    };
    assert_eq!(drag(-40), 360.);
    // The workspace keeps 360 of the 880 points beside the sidebar.
    assert_eq!(drag(-300), 520.);
    assert_eq!(drag(400), 240.);
    let widths = [360., 520., 240.].map(ExplorerMoved::Width);
    assert_eq!(*moves.borrow(), widths);
}

#[test]
fn on_a_phone_the_explorer_comes_from_the_right() {
    let (mut driver, moves) = exploring(PHONE, WindowButtons::Outside, true);
    let at = |driver: &mut Driver| {
        let explorer = driver.find(&names::EXPLORER)?;
        Some(f32::from(explorer.left()).round())
    };
    assert_eq!(at(&mut driver), None, "it starts closed there");
    assert_places(
        &mut driver,
        &[(names::EXPLORER_TOGGLE, [334., 14., 44., 44.])],
    );

    driver.touch(point(px(380.), px(400.)), &[(-20., 0.); 10], SLOWLY);
    assert_eq!(at(&mut driver), Some(210.));
    assert_eq!(driver.find(&names::SIDEBAR), None);
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_places(&mut driver, &[(names::EXPLORER, [0., 0., 390., 844.])]);

    driver.touch(point(px(100.), px(400.)), &[(20., 0.); 10], SLOWLY);
    driver.lift(false);
    driver.wait(ARRIVED);
    assert_eq!(at(&mut driver), None);

    driver.click(&names::EXPLORER_TOGGLE);
    driver.wait(ARRIVED);
    assert_places(
        &mut driver,
        &[
            (FILE_TABS, [0., 0., 342., 44.]),
            (names::EXPLORER_CLOSE, [342., 0., 44., 44.]),
            (FILES, [0., 44., 390., 800.]),
        ],
    );
    driver.click(&names::EXPLORER_CLOSE);
    driver.wait(ARRIVED);
    assert_eq!(at(&mut driver), None);
    assert_eq!(
        *moves.borrow(),
        [true, false, true, false].map(ExplorerMoved::Over)
    );
}

#[test]
fn an_explorer_over_the_main_area_is_gone_after_the_window_was_wide() {
    let (mut driver, _) = exploring(PHONE, WindowButtons::Outside, false);
    driver.click(&names::EXPLORER_TOGGLE);
    driver.wait(ARRIVED);
    driver.resize(DESKTOP);
    assert_eq!(driver.find(&names::EXPLORER), None);
    driver.resize(PHONE);
    assert_eq!(driver.find(&names::EXPLORER), None);
}

#[test]
fn the_row_and_the_button_ask_for_the_usage() {
    let own = [names::SIDEBAR_USAGE, names::SIDEBAR_USAGE_ICON];
    for (has_row, name) in [true, false].into_iter().zip(own) {
        let asked = Rc::new(RefCell::new(vec![]));
        let hears = asked.clone();
        let mut driver = Driver::open(DESKTOP, Preference::Auto, move |window, cx| {
            let mut shell = Shell::new(window, cx);
            shell.show_usage(has_row, cx);
            shell.start(cx);
            let own = cx.entity();
            cx.subscribe(&own, move |_, _, asked: &Asked, _| {
                hears.borrow_mut().push(*asked);
            })
            .detach();
            shell
        });
        driver.click(&name);
        assert_eq!(asked.take(), [Asked::Usage]);
    }
}

#[test]
fn the_buttons_for_a_new_workspace_ask_for_one() {
    for (size, opens) in [(DESKTOP, false), (PHONE, true)] {
        let asked = Rc::new(RefCell::new(0));
        let count = asked.clone();
        let mut driver = Driver::open(size, Preference::Auto, move |window, cx| {
            let mut shell = Shell::new(window, cx);
            shell.start(cx);
            let own = cx.entity();
            cx.subscribe(&own, move |_, _, asked: &Asked, _| {
                assert_eq!(*asked, Asked::NewWorkspace);
                *count.borrow_mut() += 1;
            })
            .detach();
            shell
        });
        if opens {
            driver.click(&names::MENU_BUTTON);
            driver.wait(Duration::from_secs(1));
        }
        driver.click(&names::SIDEBAR_NEW_WORKSPACE);
        assert_eq!(asked.take(), 1);
    }
}

#[test]
fn it_tells_that_the_user_does_something() {
    let mut driver = started(DESKTOP);
    let times = Rc::new(Cell::new(0));
    let heard = times.clone();
    driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("a shell");
        cx.subscribe(&shell, move |_, _: &Active, _| heard.set(heard.get() + 1))
            .detach();
    });
    driver.move_mouse(point(px(600.), px(400.)));
    assert_eq!(times.take(), 0, "a mouse that only moves says nothing");
    driver.click_at(point(px(600.), px(400.)));
    assert_eq!(times.take(), 1);
    driver.press("a");
    assert_eq!(times.take(), 1);
    driver.scroll(&names::SIDEBAR, 10.);
    assert_eq!(times.take(), 1);
}
