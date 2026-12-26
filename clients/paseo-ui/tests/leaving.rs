//! Links that lead out of the app, and the question before one opens another program.

use std::rc::Rc;
use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_content::links::{Place, SettingsPage};
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::leaving::{ALWAYS, CANCEL, Leaving, OPEN, QUESTION, URL, open};
use paseo_ui::names::SHEET_CLOSE;
use paseo_ui::shell::Shell;
use paseo_ui::storage::{Memory, Storage};
use paseo_ui::theme::Preference;

const WIDE: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const KEPT: &str = "@paseo:external-protocols";

fn start(kept: Option<&str>, size: Size<Pixels>) -> (Driver, Rc<Memory>) {
    let storage = Rc::new(Memory::default());
    if let Some(kept) = kept {
        storage.write(KEPT, kept);
    }
    let device = Device {
        storage: storage.clone(),
        ..Device::forgetful()
    };
    let driver = Driver::open_on(device, size, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.start(cx);
        shell
    });
    (driver, storage)
}

fn settle(driver: &mut Driver) {
    for _ in 0..40 {
        driver.wait(Duration::from_millis(16));
    }
}

fn follow(driver: &mut Driver, url: &str) -> Option<Place> {
    let place = driver.update(|_, cx| open(url, cx));
    settle(driver);
    place
}

fn asks(driver: &mut Driver) -> bool {
    driver.find(&QUESTION).is_some()
}

#[test]
fn only_other_programs_need_an_answer() {
    let (mut driver, _) = start(None, WIDE);
    assert_eq!(follow(&mut driver, "https://example.com/a"), None);
    assert_eq!(
        driver.opened_url().as_deref(),
        Some("https://example.com/a")
    );
    let place = follow(&mut driver, "paseo://settings/chat");
    assert_eq!(place, Some(Place::Settings(Some(SettingsPage::Chat))));
    for url in ["file:///etc/hosts", "javascript:alert(1)", "src/main.rs"] {
        assert_eq!(follow(&mut driver, url), None);
    }
    assert!(!asks(&mut driver));
    assert_eq!(
        driver.opened_url().as_deref(),
        Some("https://example.com/a")
    );
}

#[test]
fn a_program_opens_after_a_yes() {
    for size in [WIDE, PHONE] {
        let (mut driver, storage) = start(None, size);
        let no: [fn(&mut Driver); 3] = [
            |driver| driver.click(&CANCEL),
            |driver| driver.click(&SHEET_CLOSE),
            |driver| driver.press("escape"),
        ];
        for no in no {
            follow(&mut driver, "vscode://a");
            assert!(asks(&mut driver));
            assert!(driver.find(&URL).is_some());
            no(&mut driver);
            settle(&mut driver);
            assert!(!asks(&mut driver));
            assert_eq!(driver.opened_url(), None);
        }
        follow(&mut driver, "VSCODE://b");
        driver.click(&OPEN);
        settle(&mut driver);
        assert_eq!(driver.opened_url().as_deref(), Some("vscode://b"));
        assert_eq!(storage.read(KEPT), None);
        // The switch is off again each time.
        follow(&mut driver, "vscode://c");
        assert_eq!(driver.heard(&ALWAYS).unwrap().is_on, Some(false));
        driver.click(&ALWAYS);
        driver.click(&OPEN);
        settle(&mut driver);
        assert_eq!(driver.opened_url().as_deref(), Some("vscode://c"));
        follow(&mut driver, "vscode://d");
        assert!(!asks(&mut driver));
        assert_eq!(driver.opened_url().as_deref(), Some("vscode://d"));
        assert!(storage.read(KEPT).unwrap().contains("vscode:"));
        // Another program needs its own answer.
        follow(&mut driver, "cursor://e");
        assert!(asks(&mut driver));
    }
}

#[test]
fn links_wait_for_each_other() {
    let (mut driver, _) = start(None, WIDE);
    follow(&mut driver, "vscode://a");
    follow(&mut driver, "vscode://a");
    follow(&mut driver, "cursor://b");
    driver.click(&OPEN);
    settle(&mut driver);
    assert_eq!(driver.opened_url().as_deref(), Some("vscode://a"));
    assert!(asks(&mut driver));
    driver.click(&OPEN);
    settle(&mut driver);
    assert_eq!(driver.opened_url().as_deref(), Some("cursor://b"));
    assert!(!asks(&mut driver));
}

#[test]
fn what_was_allowed_is_known_after_a_start_until_a_reset() {
    let kept = r#"{"version":1,"allowedProtocols":["vscode:"]}"#;
    let (mut driver, storage) = start(Some(kept), WIDE);
    follow(&mut driver, "vscode://a");
    assert_eq!(driver.opened_url().as_deref(), Some("vscode://a"));
    driver.update(|_, cx| Leaving::of(cx).update(cx, Leaving::reset));
    assert!(!storage.read(KEPT).unwrap().contains("vscode"));
    follow(&mut driver, "vscode://b");
    assert!(asks(&mut driver));
    // What can't be read allows nothing.
    let (mut driver, _) = start(Some("vscode:"), WIDE);
    follow(&mut driver, "vscode://a");
    assert!(asks(&mut driver));
}
