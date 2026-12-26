//! The dialog that lists the keyboard shortcuts, used without a window. Places are the original's.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{Entity, Pixels, Size, px, size};
use paseo_shortcuts::{Action, Changes, Platform, Shortcuts};
use paseo_ui::driver::Driver;
use paseo_ui::names::{self, Name};
use paseo_ui::shell::Shell;
use paseo_ui::shortcuts::{CONTENT, DIALOG, SEARCH, ShortcutsDialog, row_name};
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;

const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const LINUX: Platform = Platform {
    is_mac: false,
    is_desktop: true,
};

struct Try {
    driver: Driver,
    shortcuts: Entity<Shortcuts>,
}

impl Try {
    fn open(window: Size<Pixels>, platform: Platform) -> Self {
        let mut shell = None;
        let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
            shell = Some(cx.entity());
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            shell
        });
        let shell = shell.unwrap();
        let shortcuts = driver.update(|_, cx| cx.new(|_| Shortcuts::new(Changes::default())));
        driver.update(|window, cx| {
            let dialog = cx.new(|cx| ShortcutsDialog::new(shortcuts.clone(), platform, window, cx));
            shell.update(cx, |shell, cx| shell.open_sheet(DIALOG, dialog, window, cx));
        });
        let mut this = Self { driver, shortcuts };
        this.settle();
        this
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn heard(&mut self, row: &Name) -> Option<String> {
        self.driver.heard(row).and_then(|row| row.label)
    }

    /// Whether the row of an action is in the list.
    fn lists(&mut self, action: Action) -> bool {
        self.driver.find(&row_name(action.id())).is_some()
    }
}

#[test]
fn the_search_has_the_keyboard_and_finds_names_keys_and_sections() {
    let mut open = Try::open(DESKTOP, LINUX);
    assert!(open.driver.has_focus(&SEARCH));
    assert!(open.lists(Action::ToggleShortcuts) && open.lists(Action::ToggleSettings));
    let expected =
        "Show keyboard shortcuts, ?, Available when focus is not in a text field or terminal.";
    let row = row_name(Action::ToggleShortcuts.id());
    assert_eq!(open.heard(&row).as_deref(), Some(expected));

    let select_all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    // A name, a section and keys.
    for (wanted, found, other) in [
        ("new term", Action::NewTerminal, Action::ToggleShortcuts),
        ("LAYOUT", Action::ToggleSidebar, Action::NewTerminal),
        ("ctrl+,", Action::ToggleSettings, Action::NewTerminal),
    ] {
        open.driver.type_text(wanted);
        open.settle();
        assert!(open.lists(found) && !open.lists(other), "{wanted}");
        open.driver.press(select_all);
        open.driver.press("backspace");
    }
    open.driver.type_text("nothing like it");
    open.settle();
    assert!(!open.lists(Action::ToggleSettings));
    assert_eq!(open.driver.find(&CONTENT).unwrap().size.width, px(470.));
}

#[test]
fn it_shows_what_a_person_changed() {
    let mut open = Try::open(DESKTOP, LINUX);
    let row = row_name(Action::ToggleSettings.id());
    assert_eq!(open.heard(&row).as_deref(), Some("Toggle settings, Ctrl+,"));
    for (keys, expected) in [
        (Some("Ctrl+K Ctrl+S"), "Toggle settings, Ctrl+K Ctrl+S"),
        (None, "Toggle settings, Not set"),
    ] {
        let shortcuts = open.shortcuts.clone();
        open.driver.update(|_, cx| {
            shortcuts.update(cx, |shortcuts, cx| {
                let all = shortcuts.all().iter();
                let mut all = all.filter(|it| it.action == Action::ToggleSettings);
                let id = all.find(|it| it.is_on(LINUX)).expect("a shortcut").id;
                let mut changes = Changes::default();
                match keys {
                    Some(keys) => changes.choose(id, keys),
                    None => changes.take_away(id),
                }
                shortcuts.change(changes);
                cx.notify();
            });
        });
        open.settle();
        assert_eq!(open.heard(&row).as_deref(), Some(expected));
    }
}

#[test]
fn a_mac_has_its_own_keys() {
    let mac = Platform {
        is_mac: true,
        is_desktop: true,
    };
    let mut open = Try::open(DESKTOP, mac);
    let row = row_name(Action::ToggleSettings.id());
    assert_eq!(open.heard(&row).as_deref(), Some("Toggle settings, ⌘,"));
}

#[test]
fn escape_closes_it_also_with_a_text_in_the_search() {
    let mut open = Try::open(DESKTOP, LINUX);
    open.driver.type_text("pane");
    open.driver.press("escape");
    open.settle();
    assert!(open.driver.find(&DIALOG).is_none());
}

#[test]
fn a_dialog_and_a_sheet_have_it_where_the_original_does() {
    let card = Name::new("keyboard-shortcuts-dialog-card");
    let mut open = Try::open(DESKTOP, LINUX);
    let place = open.driver.find(&card).unwrap();
    assert_eq!(place.size.width, px(520.));
    assert!((place.top() - px(80.5)).abs() <= px(0.5));

    // It covers 70 % of a phone.
    let mut open = Try::open(PHONE, LINUX);
    let place = open.driver.find(&card).unwrap();
    assert!((place.top() - px(253.)).abs() <= px(0.5), "{place:?}");
    assert!(open.driver.has_focus(&SEARCH));
    open.driver.click(&names::SHEET_CLOSE);
    open.settle();
    assert!(open.driver.find(&DIALOG).is_none());
}
