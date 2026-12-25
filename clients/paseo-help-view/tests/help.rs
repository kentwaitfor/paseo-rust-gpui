//! The menus and the report, used without a window. Places are the original's.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Task, Window, px, size};
use paseo_help_view::{Diagnostics, HelpButton, HostVersion, Stage, Version, Wish, names};
use paseo_ui::driver::Driver;
use paseo_ui::footer::FooterAction;
use paseo_ui::names::{
    MENU_BUTTON, Name, SIDEBAR_ADD_PROJECT, SIDEBAR_ARCHIVED, SIDEBAR_FOOTER_OVERFLOW,
    SIDEBAR_HELP, SIDEBAR_MORE, SIDEBAR_SCHEDULES, SIDEBAR_USAGE_ICON,
};
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{Menus, Shell};
use paseo_ui::storage::storage;
use paseo_ui::theme::Preference;
use paseo_ui::toast::TOAST;
use paseo_ui::window_buttons::WindowButtons;

const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const REPORT: &str = include_str!("report.txt");

type Wishes = Rc<RefCell<Vec<Wish>>>;

struct App {
    driver: Driver,
    footer: Entity<HelpButton>,
    phone: Entity<HelpButton>,
    wishes: Wishes,
    shell: Entity<Shell>,
}

fn host(id: &str, label: &'static str, version: Version) -> HostVersion {
    HostVersion {
        id: id.into(),
        label: label.into(),
        version,
    }
}

fn known(version: &str) -> Version {
    Version::Known(version.into())
}

fn open(window: Size<Pixels>) -> App {
    open_with(window, Pointer::Mouse, None)
}

fn open_with(
    window: Size<Pixels>,
    pointer: Pointer,
    // Of a sidebar that has the usage in its footer.
    width: Option<f32>,
) -> App {
    let wishes = Wishes::default();
    let mut parts = None;
    let (heard, slot) = (wishes.clone(), &mut parts);
    let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
        cx.set_global(pointer);
        if let Some(width) = width {
            let kept = format!(r#"{{"version":17,"state":{{"sidebarWidth":{width}}}}}"#);
            storage(cx).write("panel-state", &kept);
        }
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        shell.start(cx);
        let footer = cx.new(HelpButton::in_footer);
        let rest = cx.new(HelpButton::in_full_footer);
        let phone = cx.new(HelpButton::on_phone);
        for button in [&footer, &rest, &phone] {
            let heard = heard.clone();
            cx.subscribe(button, move |_, _, wish: &Wish, _| {
                heard.borrow_mut().push(*wish);
            })
            .detach();
            button.update(cx, |button, cx| {
                button.show_hosts(vec![host("srv", "box", known("0.22.4"))], cx);
            });
        }
        let menus = Menus {
            help: Some(footer.clone().into()),
            rest: Some(HelpButton::rest_of_footer(&rest)),
            more: Some(phone.clone().into()),
        };
        shell.show_menus(menus, cx);
        shell.show_usage(width.is_none(), cx);
        *slot = Some((footer, phone, cx.entity()));
        shell
    });
    settle(&mut driver);
    let (footer, phone, shell) = parts.expect("it was opened");
    App {
        driver,
        footer,
        phone,
        wishes,
        shell,
    }
}

/// What slides or fades has time for it.
fn settle(driver: &mut Driver) {
    for _ in 0..5 {
        driver.wait(Duration::from_millis(500));
    }
}

impl App {
    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        settle(&mut self.driver);
    }

    #[track_caller]
    fn is_at(&mut self, name: &Name, place: [f32; 4]) {
        let found = self.driver.find(name).expect("it is there");
        let (origin, size) = (found.origin, found.size);
        let found = [origin.x, origin.y, size.width, size.height].map(f32::from);
        let is_near = found.iter().zip(place).all(|(a, b)| (a - b).abs() <= 0.5);
        assert!(is_near, "{} is at {found:?}, not {place:?}", name.as_str());
    }

    fn version(&mut self, id: &str) -> Option<String> {
        self.driver.heard(&names::host_version(id))?.label
    }
}

#[test]
fn the_menu_opens_over_its_button_in_the_footer() {
    let mut app = open(DESKTOP);
    assert!(app.driver.find(&names::HELP_MENU).is_none());
    app.is_at(&SIDEBAR_HELP, [255., 766., 28., 28.]);
    app.click(&SIDEBAR_HELP);
    app.is_at(&names::HELP_MENU, [8., 490., 280., 268.]);
    app.is_at(&names::SHORTCUTS, [13., 521., 270., 28.]);
    app.is_at(&names::WHATS_NEW, [13., 549., 270., 28.]);
    app.is_at(&names::RUN_DIAGNOSTICS, [13., 577., 270., 28.]);
    app.is_at(&names::DISCORD, [13., 640., 270., 28.]);
    app.is_at(&names::ISSUE, [13., 668., 270., 28.]);
    app.is_at(&names::APP_VERSION, [9., 713., 278., 14.]);
    app.is_at(&names::host_version("srv"), [9., 731., 278., 14.]);
    app.driver.press("escape");
    settle(&mut app.driver);
    assert!(app.driver.find(&names::HELP_MENU).is_none());
    assert!(app.wishes.borrow().is_empty());
}

/// The places of the original's app at these widths, in a window of 1280 by 800.
#[test]
fn a_menu_has_what_finds_no_room_in_the_footer() {
    let line = [
        FooterAction::AddProject,
        FooterAction::Usage,
        FooterAction::Hosts,
        FooterAction::Schedules,
        FooterAction::Archived,
        FooterAction::Help,
        FooterAction::Settings,
    ]
    .map(FooterAction::name);
    let finger = Pointer::Finger;
    let mouse = Pointer::Mouse;
    for (width, pointer, places, more) in [
        (200., finger, vec![(0, 8.), (2, 52.), (6, 147.)], Some(103.)),
        (
            280.,
            finger,
            vec![(0, 8.), (2, 52.), (3, 96.), (6, 227.)],
            Some(183.),
        ),
        (
            326.,
            finger,
            vec![
                (0, 8.),
                (1, 52.),
                (2, 96.),
                (3, 140.),
                (4, 184.),
                (5, 229.),
                (6, 273.),
            ],
            None,
        ),
        (
            200.,
            mouse,
            vec![(0, 8.), (2, 36.), (3, 64.), (4, 92.), (6, 163.)],
            Some(135.),
        ),
        // A laptop with a screen to touch has a mouse too, so all of them fit.
        (
            220.,
            mouse,
            vec![
                (0, 8.),
                (1, 36.),
                (2, 64.),
                (3, 92.),
                (4, 120.),
                (5, 155.),
                (6, 183.),
            ],
            None,
        ),
    ] {
        let mut app = open_with(size(px(1280.), px(800.)), pointer, Some(width));
        let (top, side) = match pointer {
            Pointer::Finger => (750., 44.),
            Pointer::Mouse => (766., 28.),
        };
        for (at, name) in line.iter().enumerate() {
            match places.iter().find(|(own, _)| *own == at) {
                Some((_, left)) => app.is_at(name, [*left, top, side, side]),
                None => assert!(app.driver.find(name).is_none(), "{width} {}", name.as_str()),
            }
        }
        match more {
            Some(left) => app.is_at(&SIDEBAR_FOOTER_OVERFLOW, [left, top, side, side]),
            None => assert!(app.driver.find(&SIDEBAR_FOOTER_OVERFLOW).is_none()),
        }
    }
}

#[test]
fn that_menu_has_the_help_on_a_page() {
    let mut app = open_with(size(px(1280.), px(800.)), Pointer::Finger, Some(200.));
    app.click(&SIDEBAR_FOOTER_OVERFLOW);
    app.is_at(&names::REST_MENU, [8., 556., 240., 186.]);
    app.is_at(&SIDEBAR_USAGE_ICON, [13., 561., 230., 44.]);
    app.is_at(&SIDEBAR_SCHEDULES, [13., 605., 230., 44.]);
    app.is_at(&SIDEBAR_ARCHIVED, [13., 649., 230., 44.]);
    app.is_at(&SIDEBAR_HELP, [13., 693., 230., 44.]);
    app.click(&SIDEBAR_SCHEDULES);
    assert_eq!(app.wishes.take(), [Wish::Schedules]);
    assert!(app.driver.find(&names::REST_MENU).is_none());

    app.click(&SIDEBAR_FOOTER_OVERFLOW);
    app.click(&SIDEBAR_HELP);
    // Nobody has a keyboard there.
    assert!(app.driver.find(&names::SHORTCUTS).is_none());
    for (name, top) in [
        (names::WHATS_NEW, 521.),
        (names::RUN_DIAGNOSTICS, 565.),
        (names::DISCORD, 644.),
        (names::ISSUE, 688.),
    ] {
        let found = app.driver.find(&name).expect("it is there");
        assert_eq!((found.left(), found.top()), (px(247.), px(top)));
    }
    app.driver.press("escape");
    settle(&mut app.driver);
    assert!(app.driver.find(&names::REST_MENU).is_none());
}

#[test]
fn others_hear_what_was_chosen() {
    let mut app = open(DESKTOP);
    for (name, wish) in [
        (names::SHORTCUTS, Wish::Shortcuts),
        (names::RUN_DIAGNOSTICS, Wish::Diagnostics),
    ] {
        app.click(&SIDEBAR_HELP);
        app.click(&name);
        assert!(app.driver.find(&names::HELP_MENU).is_none());
        assert_eq!(app.wishes.take(), [wish]);
    }
    // It opens in the browser.
    app.click(&SIDEBAR_HELP);
    app.click(&names::ISSUE);
    assert!(app.wishes.borrow().is_empty());
    assert!(app.driver.find(&names::HELP_MENU).is_none());
}

#[test]
fn it_shows_the_version_of_each_host() {
    let mut app = open(DESKTOP);
    let hosts = vec![
        host("plain", "One", known(" 0.22.4 ")),
        host("ready", "Two", known("v1")),
        host("empty", "Three", known(" ")),
        host("silent", "Four", Version::Unknown),
        host("away", "Five", Version::Offline),
    ];
    let footer = app.footer.clone();
    app.driver
        .update(|_, cx| footer.update(cx, |button, cx| button.show_hosts(hosts, cx)));
    app.click(&SIDEBAR_HELP);
    let shown = ["plain", "ready", "empty", "silent", "away"].map(|id| app.version(id));
    let shown = shown.map(|version| version.expect("it is read out"));
    let wanted = [
        "One v0.22.4",
        "Two v1",
        "Three \u{2014}",
        "Four \u{2014}",
        "Five Offline",
    ];
    assert_eq!(shown, wanted);
}

#[test]
fn a_phone_has_the_rest_of_the_footer_in_a_sheet() {
    let mut app = open(PHONE);
    app.click(&MENU_BUTTON);
    app.is_at(&SIDEBAR_MORE, [100., 788., 40., 40.]);
    app.click(&SIDEBAR_MORE);
    app.is_at(&names::ARCHIVED, [4., 650.5, 382., 44.]);
    app.is_at(&SIDEBAR_SCHEDULES, [4., 694.5, 382., 44.]);
    app.is_at(&SIDEBAR_ADD_PROJECT, [4., 747.5, 382., 44.]);
    app.is_at(&SIDEBAR_HELP, [4., 791.5, 382., 44.]);
    app.click(&SIDEBAR_HELP);
    app.is_at(&names::SHORTCUTS, [4., 524., 382., 44.]);
    app.is_at(&names::WHATS_NEW, [4., 568., 382., 44.]);
    app.is_at(&names::RUN_DIAGNOSTICS, [4., 612., 382., 44.]);
    app.is_at(&names::DISCORD, [4., 691., 382., 44.]);
    app.is_at(&names::ISSUE, [4., 735., 382., 44.]);
    app.click(&names::RUN_DIAGNOSTICS);
    assert_eq!(app.wishes.take(), [Wish::Diagnostics]);
    assert!(app.driver.find(&names::MORE_MENU).is_none());
}

#[test]
fn the_sheet_has_the_usage_if_the_sidebar_has_not() {
    let mut app = open(PHONE);
    app.click(&MENU_BUTTON);
    app.click(&SIDEBAR_MORE);
    assert!(app.driver.find(&SIDEBAR_USAGE_ICON).is_none());
    let phone = app.phone.clone();
    app.driver
        .update(|_, cx| phone.update(cx, |button, cx| button.show_usage(false, cx)));
    settle(&mut app.driver);
    app.click(&SIDEBAR_USAGE_ICON);
    assert_eq!(app.wishes.take(), [Wish::Usage]);
}

/// Opens a report that others finish. Also returns how often it was begun.
fn report(app: &mut App) -> (Entity<Diagnostics>, Rc<Cell<usize>>) {
    let begun = Rc::new(Cell::new(0));
    let (count, shell) = (begun.clone(), app.shell.clone());
    let sheet = app.driver.update(|window: &mut Window, cx| {
        let sheet = cx.new(|cx: &mut Context<Diagnostics>| {
            let collect = Rc::new(move |_, _: &mut gpui::App| {
                count.set(count.get() + 1);
                Task::ready(())
            });
            Diagnostics::new(collect, cx)
        });
        let own = sheet.clone();
        shell.update(cx, |shell, cx| {
            shell.open_sheet(names::DIAGNOSTICS, own, window, cx);
        });
        sheet
    });
    settle(&mut app.driver);
    (sheet, begun)
}

fn copied(app: &mut App) -> Option<String> {
    let clipboard = app.driver.update(|_, cx| cx.read_from_clipboard());
    clipboard?.text()
}

#[test]
fn a_report_can_be_copied_once_it_is_ready() {
    let mut app = open(DESKTOP);
    let (sheet, begun) = report(&mut app);
    assert!(app.driver.find(&names::progress("all")).is_some());
    app.driver.update(|_, cx| {
        sheet.update(cx, |sheet, cx| {
            sheet.progress("client", "Client", Stage::Running, cx);
            sheet.progress("client", "Client", Stage::Done, cx);
            sheet.progress("host:srv", "box", Stage::Failed, cx);
        });
    });
    settle(&mut app.driver);
    assert!(app.driver.find(&names::progress("all")).is_none());
    assert!(app.driver.find(&names::progress("client")).is_some());
    assert!(app.driver.find(&names::progress("host:srv")).is_some());
    app.click(&names::COPY);
    app.click(&names::REFRESH);
    assert_eq!((copied(&mut app), begun.get()), (None, 1));

    app.driver
        .update(|_, cx| sheet.update(cx, |sheet, cx| sheet.finish(REPORT.into(), cx)));
    settle(&mut app.driver);
    app.is_at(&names::COPY, [746., 101.5, 26., 26.]);
    app.is_at(&names::REFRESH, [780., 101.5, 26., 26.]);
    app.driver.click(&names::COPY);
    let toast = app.driver.heard(&TOAST).and_then(|toast| toast.label);
    assert_eq!(toast.as_deref(), Some("Copied diagnostic"));
    assert_eq!(copied(&mut app).as_deref(), Some(REPORT));

    app.click(&names::REFRESH);
    assert_eq!(begun.get(), 2);
    assert!(app.driver.find(&names::REPORT).is_none());
    assert!(app.driver.find(&names::progress("all")).is_some());
}

#[test]
fn a_long_report_scrolls_and_the_sheet_stays_in_the_window() {
    for window in [DESKTOP, PHONE] {
        let mut app = open(window);
        let (sheet, _) = report(&mut app);
        let text = REPORT.repeat(20);
        app.driver
            .update(|_, cx| sheet.update(cx, |sheet, cx| sheet.finish(text, cx)));
        settle(&mut app.driver);
        let report = app.driver.find(&names::REPORT).expect("it is there");
        assert!(report.bottom() <= window.height, "{report:?}");
        assert!(report.size.height <= px(520.), "{report:?}");
        app.driver.press("escape");
        settle(&mut app.driver);
        assert!(app.driver.find(&names::REPORT).is_none());
    }
}
