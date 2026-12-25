//! What tells of downloads, used without a window. Places are the original's, whose sizes follow from
//! its styles.

use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_ui::download::{self, DISMISS, DOWNLOAD, Id, Progress, STATUS};
use paseo_ui::driver::Driver;
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;

const PHONE: Size<Pixels> = size(px(390.), px(844.));

fn open() -> Driver {
    Driver::open(PHONE, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.start(cx);
        shell
    })
}

fn begin(driver: &mut Driver, name: &'static str) -> Id {
    driver.update(|_, cx| download::begin(name, cx))
}

fn end(driver: &mut Driver, id: Id, result: Result<(), &str>) {
    let result = result.map_err(String::from);
    driver.update(|_, cx| download::end(id, result, cx));
}

fn status(driver: &mut Driver) -> Option<String> {
    driver.heard(&STATUS)?.label
}

#[test]
fn the_last_one_is_told_until_it_is_done_for_a_while() {
    let mut driver = open();
    let first = begin(&mut driver, "first");
    assert_eq!(status(&mut driver).as_deref(), Some("Starting..."));
    let half = Progress::new(1, 2, Duration::from_secs(1)).unwrap();
    driver.update(|_, cx| download::progress(first, half, cx));
    assert_eq!(status(&mut driver).as_deref(), Some("50% · 1 B/s · 1s"));

    let second = begin(&mut driver, "second");
    end(&mut driver, first, Err("No"));
    driver.wait(Duration::from_secs(10));
    assert_eq!(status(&mut driver).as_deref(), Some("Starting..."));
    end(&mut driver, second, Ok(()));
    assert_eq!(status(&mut driver).as_deref(), Some("Download complete"));
    driver.wait(Duration::from_millis(2990));
    assert_eq!(status(&mut driver).as_deref(), Some("Download complete"));
    // Then it is the turn of the one before.
    driver.wait(Duration::from_millis(20));
    assert_eq!(status(&mut driver).as_deref(), Some("No"));
    driver.click(&DISMISS);
    assert!(driver.find(&DOWNLOAD).is_none());
}

#[test]
fn it_is_at_the_bottom_from_edge_to_edge() {
    let mut driver = open();
    begin(&mut driver, "a file");
    let place = driver.find(&DOWNLOAD).unwrap();
    assert_eq!(place.left(), px(16.));
    assert_eq!(place.right(), px(390. - 16.));
    assert_eq!(place.bottom(), px(844. - 16.));
    assert!(driver.find(&DISMISS).is_none());
}
