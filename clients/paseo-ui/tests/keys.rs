//! The keys of the window, and what they do through the table of shortcuts.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Context, Entity, FocusHandle, KeyDownEvent, Keystroke, Modifiers, ModifiersChangedEvent,
    Pixels, PlatformInput, Size, Task, Window, div, px, size,
};
use paseo_shortcuts::{Action, Id, Keys};
use paseo_ui::driver::Driver;
use paseo_ui::names::{self, Name};
use paseo_ui::question::{self, NO, Question};
use paseo_ui::rename::Rename;
use paseo_ui::shell::{Asked, Screen, Shell};
use paseo_ui::shortcut::Keyboard;
use paseo_ui::shortcuts::{DIALOG, ShortcutStore, WEB_PAGE, platform, run_unused};
use paseo_ui::theme::Preference;

const WINDOW: Size<Pixels> = size(px(1200.), px(800.));
const RENAME: Name = Name::new("rename");
/// The dialog with the shortcuts.
const HELP: &str = "shift-?";

struct Try {
    driver: Driver,
    shell: Entity<Shell>,
    asked: Rc<RefCell<Vec<Asked>>>,
}

impl Try {
    fn open() -> Self {
        let mut shell = None;
        let asked = Rc::new(RefCell::new(vec![]));
        let notes = asked.clone();
        let driver = Driver::open(WINDOW, Preference::Auto, |window, cx| {
            let own = cx.entity();
            cx.subscribe(&own, move |_, _, what: &Asked, _| {
                notes.borrow_mut().push(*what);
            })
            .detach();
            shell = Some(own);
            let mut shell = Shell::new(window, cx);
            shell.start(cx);
            shell
        });
        Self {
            driver,
            shell: shell.unwrap(),
            asked,
        }
    }

    /// Whether the sidebar is there.
    fn has_sidebar(&mut self) -> bool {
        self.driver.find(&names::SIDEBAR).is_some()
    }

    fn lists_keys(&mut self) -> bool {
        // Until it came or went.
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
        self.driver.find(&DIALOG).is_some()
    }

    /// Gives the first shortcut of an action other keys.
    fn choose(&mut self, action: Action, keys: &str) {
        let keys = Keys::read(keys).expect("keys");
        self.driver.update(|_, cx| {
            let store = ShortcutStore::of(cx);
            let id = id_of(action, cx);
            store.choose(id, &keys, cx);
        });
    }
}

fn id_of(action: Action, cx: &gpui::App) -> Id {
    let on = platform(cx);
    let shortcuts = ShortcutStore::of(cx).shortcuts().read(cx);
    let mut all = shortcuts.all().iter();
    let own = all.find(|own| own.action == action && own.is_on(on));
    own.expect("a shortcut").id
}

/// The one for the left sidebar.
const fn usual() -> &'static str {
    match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-b",
        Keyboard::Other => "ctrl-b",
    }
}

#[test]
fn other_keys_count_as_soon_as_they_are_chosen() {
    let mut own = Try::open();
    own.choose(Action::ToggleSidebar, "Alt+J");
    own.driver.press(usual());
    assert!(own.has_sidebar());
    own.driver.press("alt-j");
    assert!(!own.has_sidebar());

    own.driver.update(|_, cx| {
        let id = id_of(Action::ToggleSidebar, cx);
        ShortcutStore::of(cx).take_away(id, cx);
    });
    own.driver.press("alt-j");
    assert!(!own.has_sidebar());
}

#[test]
fn several_keys_count_one_after_the_other() {
    let mut own = Try::open();
    own.choose(Action::ToggleSidebar, "Alt+J S");
    own.driver.press("alt-j");
    assert!(own.has_sidebar());
    own.driver.press("s");
    assert!(!own.has_sidebar());

    // Too late, and then another key between them.
    own.driver.press("alt-j");
    own.driver.wait(Duration::from_secs(2));
    own.driver.press("s alt-j x s");
    assert!(!own.has_sidebar());
}

/// Has the keyboard, as a web page does.
struct Page(FocusHandle);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().key_context(WEB_PAGE).track_focus(&self.0)
    }
}

#[test]
fn a_web_page_has_its_keys_before_the_shortcuts() {
    let mut own = Try::open();
    let shell = own.shell.clone();
    own.driver.update(|window, cx| {
        let focus = cx.focus_handle();
        let body = cx.new(|_| Page(focus.clone())).into();
        let screen = Screen {
            header: None,
            actions: None,
            body,
        };
        shell.update(cx, |shell, cx| shell.show(screen, cx));
        focus.focus(window, cx);
    });
    own.driver.press(usual());
    assert!(own.has_sidebar());
    let unused = |own: &mut Try, key: &'static str, repeats| {
        let key = Keystroke::parse(key).expect("a key");
        own.driver
            .update(|window, cx| run_unused(&key, repeats, true, window, cx));
    };
    unused(&mut own, usual(), false);
    assert!(!own.has_sidebar());
    // What one can write with is never for the app.
    own.choose(Action::ToggleSidebar, "J");
    unused(&mut own, "j", false);
    assert!(!own.has_sidebar());
    // Several keys come one by one.
    own.choose(Action::ToggleSidebar, "Alt+J Alt+S");
    unused(&mut own, "alt-j", false);
    own.driver.press("x");
    unused(&mut own, "alt-s", false);
    assert!(own.has_sidebar());
}

/// Between two keys with Ctrl it can come up and go down again.
#[test]
fn a_modifier_alone_or_another_size_of_the_window_ends_nothing() {
    let mut own = Try::open();
    own.choose(Action::ToggleSidebar, "Ctrl+K Ctrl+J");
    let hold = |own: &mut Try, control| {
        let event = ModifiersChangedEvent {
            modifiers: Modifiers {
                control,
                ..Modifiers::default()
            },
            capslock: gpui::Capslock::default(),
        };
        own.driver.update(|window, cx| {
            window.dispatch_event(PlatformInput::ModifiersChanged(event), cx);
        });
    };
    hold(&mut own, true);
    own.driver.press("ctrl-k");
    hold(&mut own, false);
    own.driver.resize(size(px(1100.), px(800.)));
    hold(&mut own, true);
    own.driver.press("ctrl-j");
    assert!(!own.has_sidebar());
}

#[test]
fn the_choice_of_the_user_goes_before_what_has_the_same_keys() {
    let mut own = Try::open();
    let project = match Keyboard::NATIVE {
        Keyboard::Mac => "Cmd+O",
        Keyboard::Other => "Ctrl+O",
    };
    own.choose(Action::ToggleSidebar, project);
    own.driver.press(match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-o",
        Keyboard::Other => "ctrl-o",
    });
    assert!(!own.has_sidebar());
    assert_eq!(own.asked.take(), []);
}

#[test]
fn no_shortcut_runs_while_keys_are_chosen() {
    let mut own = Try::open();
    let recording = own.driver.update(|_, cx| ShortcutStore::of(cx).record());
    own.driver.press(usual());
    assert!(own.has_sidebar());
    drop(recording);
    own.driver.press(usual());
    assert!(!own.has_sidebar());
}

#[test]
fn a_key_opens_the_list_of_shortcuts_and_closes_it() {
    let mut own = Try::open();
    own.driver.press(HELP);
    assert!(own.lists_keys());
    own.driver.press("escape");
    assert!(!own.lists_keys());
}

#[test]
fn the_list_of_shortcuts_opens_only_once_while_its_key_is_held() {
    let mut own = Try::open();
    let hold = |own: &mut Try, is_held| {
        let keystroke = Keystroke::parse(HELP).expect("a key");
        let event = KeyDownEvent {
            keystroke,
            is_held,
            prefer_character_input: false,
        };
        own.driver.update(|window, cx| {
            window.dispatch_event(PlatformInput::KeyDown(event), cx);
        });
    };
    hold(&mut own, true);
    assert!(!own.lists_keys());
    hold(&mut own, false);
    assert!(own.lists_keys());
}

#[test]
fn a_sheet_keeps_what_is_behind_it() {
    let mut own = Try::open();
    let shell = own.shell.clone();
    own.driver.update(|window, cx| {
        let save = Box::new(|_: String, _: &mut gpui::App| Task::ready(Ok(())));
        let rename = cx.new(|cx| Rename::new(RENAME, "Rename", "a".into(), 9, save, window, cx));
        shell.update(cx, |shell, cx| shell.open_sheet(RENAME, rename, window, cx));
    });
    own.driver.press(usual());
    assert!(own.has_sidebar());
    // It has no room beside it, and in its field this is a letter.
    own.driver.press(HELP);
    assert!(!own.lists_keys());
}

#[test]
fn a_question_has_its_answer_first() {
    let mut own = Try::open();
    let answer = Rc::new(Cell::new(None));
    let told = answer.clone();
    own.driver.update(|window, cx| {
        let asked = question::ask(Question::new("Close?", "It ends.", "Close"), window, cx);
        cx.spawn(async move |_| told.set(Some(asked.await)))
            .detach();
    });
    own.driver.press(usual());
    assert!(own.has_sidebar());
    own.driver.click(&NO);
    assert_eq!(answer.get(), Some(false));
    own.driver.press(usual());
    assert!(!own.has_sidebar());
}

#[test]
fn the_app_hears_of_the_settings_and_of_new_projects() {
    let mut own = Try::open();
    let (settings, project) = match Keyboard::NATIVE {
        Keyboard::Mac => ("cmd-,", "cmd-o"),
        Keyboard::Other => ("ctrl-,", "ctrl-o"),
    };
    own.driver.press(settings);
    own.driver.press(project);
    assert_eq!(own.asked.take(), [Asked::ToggleSettings, Asked::AddProject]);
}
