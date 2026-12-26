//! The screen for a daemon that did not start, used without a window.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Entity, Pixels, Size, px, size};
use paseo_help_view::{FailedStart, Log, Retry, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::{QUITTING, STARTUP_SPLASH};
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;

const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));
const SMALL: Size<Pixels> = size(px(500.), px(400.));

struct App {
    driver: Driver,
    retries: Rc<Cell<usize>>,
    shell: Entity<Shell>,
}

/// Every retry shows the logo again, as in the app.
fn open(window: Size<Pixels>, log: Log) -> App {
    let retries = Rc::new(Cell::new(0));
    let count = retries.clone();
    let mut own = None;
    let slot = &mut own;
    let driver = Driver::open(window, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        let failed = cx.new(|cx| FailedStart::new("exit 1\nno disk", log, cx));
        cx.subscribe(&failed, move |shell: &mut Shell, _, _: &Retry, cx| {
            count.set(count.get() + 1);
            shell.start_again(cx);
        })
        .detach();
        shell.fail_start(failed.into(), cx);
        *slot = Some(cx.entity());
        shell
    });
    App {
        driver,
        retries,
        shell: own.expect("it was opened"),
    }
}

fn log(text: &str) -> Log {
    Log {
        path: "/made/up/daemon.log".into(),
        text: text.into(),
    }
}

impl App {
    fn copied(&mut self) -> Option<String> {
        self.driver.click(&names::START_COPY);
        let clipboard = self.driver.update(|_, cx| cx.read_from_clipboard());
        clipboard?.text()
    }
}

#[test]
fn it_says_why_and_tries_again() {
    let mut app = open(DESKTOP, log("one\ntwo"));
    assert!(app.driver.find(&STARTUP_SPLASH).is_none());
    let heard = app.driver.heard(&names::START_PROBLEM);
    let why = heard.and_then(|heard| heard.label);
    assert_eq!(why.as_deref(), Some("exit 1\nno disk"));
    let copied = app.copied();
    assert_eq!(copied.as_deref(), Some("/made/up/daemon.log\n\none\ntwo"));
    app.driver.click(&names::START_RETRY);
    assert_eq!(app.retries.get(), 1);
    assert!(app.driver.find(&names::FAILED_START).is_none());
    assert!(app.driver.find(&STARTUP_SPLASH).is_some());
}

#[test]
fn it_is_as_wide_as_in_paseo() {
    let mut app = open(DESKTOP, log("one"));
    let log = app.driver.find(&names::START_LOG).expect("the log");
    let (left, width) = (log.origin.x, log.size.width);
    assert_eq!((left, width), (px(241.), px(718.)));
    assert_eq!(log.size.height, px(198.));
    let retry = app.driver.find(&names::START_RETRY).expect("a button");
    assert_eq!(retry.origin.y, log.bottom() + px(25.));
}

#[test]
fn without_a_log_it_says_so() {
    let mut app = open(DESKTOP, Log::default());
    assert_eq!(app.copied().as_deref(), Some("No daemon logs available."));
}

#[test]
fn a_small_window_scrolls_to_the_buttons() {
    let mut app = open(SMALL, log(&"a line\n".repeat(100)));
    let place = |app: &mut App| app.driver.find(&names::START_RETRY).map(|it| it.origin.y);
    let before = place(&mut app).expect("a button");
    assert!(before > SMALL.height);
    app.driver.scroll(&names::START_PROBLEM, 1000.);
    app.driver.wait(Duration::from_millis(100));
    assert!(place(&mut app).expect("a button") < SMALL.height);
}

#[test]
fn quitting_covers_it() {
    let mut app = open(DESKTOP, log("one"));
    let shell = app.shell.clone();
    app.driver
        .update(|_, cx| shell.update(cx, |shell, cx| shell.quit(cx)));
    let whole = gpui::Bounds::new(gpui::Point::default(), DESKTOP);
    assert_eq!(app.driver.find(&QUITTING), Some(whole));
    app.driver.click(&names::START_RETRY);
    assert_eq!(app.retries.get(), 0);
}
