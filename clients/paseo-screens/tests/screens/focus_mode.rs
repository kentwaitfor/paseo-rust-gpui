//! Only one pane of the open workspace, and nothing around it.

use std::rc::Rc;
use std::time::Duration;

use gpui::{Pixels, px};
use paseo_shortcuts::Action;
use paseo_ui::shell::Shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::window_buttons::WindowButtons;
use paseo_ui::{names as ui, shortcuts};
use paseo_workspaces_view::names as list;

use super::panes::{kept, left, right, tab};
use super::{App, Memory, PHONE, WIDE, row};

const fn key(on_mac: &'static str, elsewhere: &'static str) -> &'static str {
    match Keyboard::NATIVE {
        Keyboard::Mac => on_mac,
        Keyboard::Other => elsewhere,
    }
}

const FOCUS: &str = key("cmd-shift-f", "ctrl-shift-f");
const SIDEBAR: &str = key("cmd-b", "ctrl-b");
const EXPLORER: &str = key("cmd-e", "ctrl-e");

/// Workspace "one" with a terminal in each of two panes, of which the left one has the focus.
fn beside(memory: &Rc<Memory>) -> App {
    let mut app = App::open_again(WIDE, memory);
    app.tell(vec![]);
    if !app.is_there(&list::EXIT_FOCUS_MODE) {
        app.driver.click(&row("one"));
    }
    app.list("one", &["a", "b"]);
    app.look_away();
    app
}

fn two_panes() -> Rc<Memory> {
    kept(&[tab("terminal", "a")], &[tab("terminal", "b")])
}

impl App {
    fn tap(&mut self, key: &str) {
        // A terminal keeps its keys, except on a Mac.
        self.driver.update(|window, cx| window.blur(cx));
        self.driver.press(key);
        self.settle();
    }

    fn has_focus_mode(&mut self) -> bool {
        let is_on = self.is_there(&list::EXIT_FOCUS_MODE);
        assert_eq!(self.is_there(&ui::HEADER), !is_on);
        is_on
    }

    /// From the button to the other end of the row.
    fn sides_of_row(&mut self) -> (Pixels, Pixels) {
        let button = self.place(&list::EXIT_FOCUS_MODE);
        (button.left(), self.place(&list::TABS).right())
    }
}

#[test]
fn one_pane_fills_the_window_until_the_user_leaves_the_mode() {
    let memory = two_panes();
    let mut app = beside(&memory);
    assert!(!app.has_focus_mode());
    assert!(app.is_there(&ui::SIDEBAR));

    app.tap(FOCUS);
    assert!(app.has_focus_mode());
    assert!(!app.is_there(&ui::SIDEBAR));
    assert_eq!(app.place(&left()).size, WIDE);
    assert!(!app.is_there(&right()));
    for gone in [
        &list::SPLIT_MENU_BUTTON,
        &list::MAXIMIZE_PANE,
        &list::RESTORE_PANE,
        &ui::EXPLORER_TOGGLE,
        &ui::MENU_BUTTON,
    ] {
        assert!(!app.is_there(gone), "{gone:?}");
    }
    // The other pane is still there.
    let went = app
        .driver
        .update(|window, cx| shortcuts::run(Action::FocusRight, window, cx));
    assert!(went);
    app.settle();
    assert!(app.is_there(&right()));
    assert!(!app.is_there(&left()));

    // The next start knows it.
    let mut app = beside(&memory);
    assert!(app.has_focus_mode());
    app.driver.click(&list::EXIT_FOCUS_MODE);
    app.settle();
    assert!(!app.has_focus_mode());
    assert!(app.is_there(&ui::SIDEBAR));
    assert!(app.is_there(&left()) && app.is_there(&right()));
    assert!(!beside(&memory).has_focus_mode());
}

#[test]
fn a_pane_that_hid_the_others_does_not_after_it() {
    let mut app = beside(&two_panes());
    app.driver.click(&list::MAXIMIZE_PANE);
    app.settle();
    // Each of the two has such a button.
    assert_ne!(app.is_there(&left()), app.is_there(&right()));
    app.tap(FOCUS);
    app.tap(FOCUS);
    assert!(app.is_there(&left()) && app.is_there(&right()));
}

#[test]
fn keys_for_the_sidebars_leave_it_and_do_what_they_are_for() {
    let mut app = beside(&two_panes());
    app.tap(FOCUS);
    app.tap(EXPLORER);
    assert!(!app.has_focus_mode());
    assert!(app.is_there(&ui::EXPLORER));

    app.tap(FOCUS);
    assert!(!app.is_there(&ui::EXPLORER));
    app.tap(SIDEBAR);
    assert!(!app.has_focus_mode());
    assert!(!app.is_there(&ui::SIDEBAR), "it was open");

    // The same from the command center changes only what is to see later.
    app.tap(FOCUS);
    let went = app
        .driver
        .update(|window, cx| shortcuts::run(Action::ToggleSidebar, window, cx));
    assert!(went);
    app.settle();
    assert!(app.has_focus_mode());
    assert!(!app.is_there(&ui::SIDEBAR));
    app.tap(FOCUS);
    assert!(app.is_there(&ui::SIDEBAR));
}

#[test]
fn it_is_only_for_a_workspace() {
    let mut app = beside(&two_panes());
    app.tap(FOCUS);
    app.tap(key("cmd-n", "ctrl-n"));
    app.settle();
    assert!(!app.is_there(&list::EXIT_FOCUS_MODE));
    assert!(app.is_there(&ui::SIDEBAR));
    app.tap(SIDEBAR);
    assert!(!app.is_there(&ui::SIDEBAR));
    app.tap(SIDEBAR);
    app.tap(FOCUS);
    app.driver.click(&row("one"));
    app.look_away();
    assert!(app.has_focus_mode());
}

#[test]
fn a_window_as_narrow_as_a_phone_stays_as_it_is() {
    let mut app = beside(&two_panes());
    app.tap(FOCUS);
    app.driver.resize(PHONE);
    app.settle();
    assert!(!app.has_focus_mode());
    app.driver.resize(WIDE);
    app.settle();
    assert!(app.has_focus_mode());
}

#[test]
fn the_row_leaves_room_for_the_buttons_of_the_window() {
    let mut app = beside(&two_panes());
    app.tap(FOCUS);
    let width = WIDE.width;
    let mut sides = |buttons| {
        app.driver.update(|window, cx| {
            let shell = window.root::<Shell>().flatten().expect("it is the root");
            shell.update(cx, |shell, cx| shell.set_window_buttons(buttons, cx));
        });
        app.driver.wait(Duration::ZERO);
        app.sides_of_row()
    };
    let beside = px(2.);
    assert_eq!(sides(WindowButtons::Outside), (beside, width));
    let (left, right) = sides(WindowButtons::System);
    assert_eq!((left, right), (px(78.) + beside, width));
    let (left, right) = sides(WindowButtons::Drawn);
    assert_eq!(left, beside);
    assert!(right < width - px(80.), "{right}");
}
