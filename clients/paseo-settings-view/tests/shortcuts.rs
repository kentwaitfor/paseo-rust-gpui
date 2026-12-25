//! The page with the keyboard shortcuts, used without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_settings_view::{AppPage, Page, names};
use paseo_shortcuts::CHANGES;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::shortcuts::ShortcutStore;
use paseo_ui::storage::storage;
use paseo_ui::theme::Preference;
use sample::{App, shell};

const WINDOW: Size<Pixels> = size(px(1200.), px(4600.));
const SETTINGS: &str = "paseo/settings.toggle";
const EFFORT: &str = "paseo/message-input.effort-cycle";
const JUMP: &str = "paseo/workspace.navigate.index";

struct Person {
    driver: Driver,
    app: App,
}

impl Person {
    fn new() -> Self {
        let mut own = None;
        let mut driver = Driver::open(WINDOW, Preference::Auto, |window, cx| {
            let (shell, app) = shell(window, cx);
            own = Some(app);
            shell
        });
        let app = own.expect("it was opened");
        driver.update(|_, cx| {
            app.screen.update(cx, |screen, cx| {
                screen.open(Page::App(AppPage::Shortcuts), cx)
            });
        });
        Self { driver, app }
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(400));
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn choose(&mut self, id: &str) {
        self.click(&names::shortcut_actions(id));
        self.click(&names::bind_shortcut(id));
    }

    fn press(&mut self, keys: &[&str]) {
        for key in keys {
            self.driver.press(key);
        }
    }

    fn kept(&mut self) -> String {
        let read = |cx: &gpui::App| storage(cx).read(CHANGES).unwrap_or_default();
        self.driver.update(|_, cx| read(cx))
    }

    fn is_recording(&mut self) -> bool {
        self.driver
            .update(|_, cx| ShortcutStore::of(cx).is_recording())
    }
}

#[test]
fn new_keys_are_kept_until_they_are_put_back() {
    let mut person = Person::new();
    assert!(!person.has(&names::RESET_SHORTCUTS));
    person.choose(SETTINGS);
    assert!(person.is_recording());
    assert!(!person.has(&names::SHORTCUT_DONE));
    // Backspace takes the last one away again.
    person.press(&["ctrl-k", "a", "backspace", "cmd-shift-left"]);
    person.click(&names::SHORTCUT_DONE);
    assert!(!person.is_recording());
    let kept = person.kept();
    assert!(
        kept.ends_with(r#":"Ctrl+K Shift+Cmd+ArrowLeft"}"#),
        "{kept}"
    );
    person.click(&names::shortcut_actions(SETTINGS));
    person.click(&names::reset_shortcut(SETTINGS));
    assert_eq!(person.kept(), "{}");
    person.click(&names::shortcut_actions(SETTINGS));
    assert!(!person.has(&names::reset_shortcut(SETTINGS)));
}

#[test]
fn while_keys_are_chosen_the_app_does_nothing_with_them() {
    let mut person = Person::new();
    let before = person.driver.find(&names::DETAIL);
    person.choose(SETTINGS);
    person.press(&["cmd-b", "escape", "tab", "enter"]);
    assert!(person.is_recording());
    assert_eq!(person.driver.find(&names::DETAIL), before);
    person.click(&names::SHORTCUT_CANCEL);
    assert!(!person.is_recording());
    assert_eq!(person.kept(), "");
}

#[test]
fn a_shortcut_without_keys_can_get_some() {
    let mut person = Person::new();
    person.click(&names::shortcut_actions(SETTINGS));
    person.click(&names::clear_shortcut(SETTINGS));
    assert!(person.kept().ends_with(":null}"));
    person.click(&names::shortcut_actions(SETTINGS));
    assert!(!person.has(&names::clear_shortcut(SETTINGS)));
    person.press(&["escape"]);
    person.click(&names::RESET_SHORTCUTS);
    assert_eq!(person.kept(), "{}");
    assert!(!person.has(&names::RESET_SHORTCUTS));
}

#[test]
fn a_row_says_what_else_its_keys_do() {
    let mut person = Person::new();
    let notice = names::shortcut_notice(SETTINGS);
    assert!(!person.has(&notice));
    person.choose(SETTINGS);
    person.press(&["cmd-b"]);
    assert!(person.has(&notice));
    person.click(&names::SHORTCUT_DONE);
    // Both rows say it now.
    assert!(person.has(&notice));
    assert!(person.has(&names::shortcut_notice("paseo/sidebar.toggle.left")));
}

#[test]
fn keys_that_only_write_cannot_be_kept() {
    let mut person = Person::new();
    person.choose(EFFORT);
    person.press(&["e"]);
    assert!(person.has(&names::shortcut_notice(EFFORT)));
    person.click(&names::SHORTCUT_DONE);
    assert!(person.is_recording());
    assert_eq!(person.kept(), "");
}

#[test]
fn a_shortcut_for_numbers_has_to_end_with_one() {
    let mut person = Person::new();
    person.choose(JUMP);
    person.press(&["ctrl-j"]);
    person.click(&names::SHORTCUT_DONE);
    assert!(person.is_recording());
    person.press(&["ctrl-3"]);
    person.click(&names::SHORTCUT_DONE);
    let kept = person.kept();
    assert!(kept.ends_with(r#":"Ctrl+J Ctrl+Digit"}"#), "{kept}");
}

#[test]
fn leaving_the_page_ends_the_choice() {
    let mut person = Person::new();
    person.choose(SETTINGS);
    let screen = person.app.screen.clone();
    person.driver.update(|_, cx| {
        screen.update(cx, |screen, cx| screen.open(Page::App(AppPage::Chat), cx));
    });
    assert!(!person.is_recording());
}
