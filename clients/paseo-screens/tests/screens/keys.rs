//! The shortcuts for the workspaces and their tabs.

use std::time::Duration;

use gpui::{Modifiers, ModifiersChangedEvent, PlatformInput};
use paseo_shortcuts::{Action, Keys};
use paseo_ui::shortcut::Keyboard;
use paseo_ui::shortcuts::{self, ShortcutStore};
use paseo_workspaces::{HostId, WorkspaceKey};
use paseo_workspaces_view::names as list;

use super::workspace_archives::ARCHIVE;
use super::{App, WIDE, agents, granted, row, with_terminals};

/// The key that is held for the numbers, and how it is written.
const HELD: (Modifiers, &str) = match Keyboard::NATIVE {
    Keyboard::Mac => (
        Modifiers {
            platform: true,
            ..NONE
        },
        "cmd",
    ),
    Keyboard::Other => (CONTROL, "ctrl"),
};
const NONE: Modifiers = Modifiers {
    control: false,
    alt: false,
    shift: false,
    platform: false,
    function: false,
};
/// The switcher has the same key everywhere.
const CONTROL: Modifiers = Modifiers {
    control: true,
    ..NONE
};

fn key(workspace: &str) -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("host".into()),
        id: workspace.into(),
    }
}

impl App {
    fn hold(&mut self, modifiers: Modifiers) {
        self.driver.update(|window, cx| {
            let event = ModifiersChangedEvent {
                modifiers,
                capslock: gpui::Capslock::default(),
            };
            window.dispatch_event(PlatformInput::ModifiersChanged(event), cx);
        });
    }

    fn with(&mut self, key: &str) {
        self.driver.press(&format!("{}-{key}", HELD.1));
    }

    fn numbers(&mut self) -> [bool; 2] {
        ["one", "two"].map(|id| self.is_there(&list::number(&key(id))))
    }

    /// Which workspace is to see, by its agent.
    fn viewed(&self) -> Option<String> {
        let asked = self.asked.take();
        let mut views = asked.iter().filter_map(|asked| asked.strip_prefix("view "));
        views.next_back().map(String::from)
    }

    fn with_agents() -> Self {
        let mut app = Self::open(WIDE);
        app.tell(agents());
        app
    }
}

#[test]
fn the_numbers_of_the_workspaces_show_while_their_key_is_held() {
    let mut app = App::with_agents();
    app.hold(HELD.0);
    assert_eq!(app.numbers(), [false, false]);
    app.driver.wait(Duration::from_millis(200));
    assert_eq!(app.numbers(), [true, true]);
    app.with("2");
    assert_eq!(app.viewed().as_deref(), Some("c"));
    app.with("1");
    assert_eq!(app.viewed().as_deref(), Some("a"));
    // There is none.
    app.with("3");
    assert_eq!(app.viewed(), None);
    app.hold(NONE);
    assert_eq!(app.numbers(), [false, false]);
}

#[test]
fn keys_go_to_the_workspace_before_and_after() {
    let mut app = App::with_agents();
    app.driver.click(&row("one"));
    app.asked.take();
    app.with("]");
    assert_eq!(app.viewed().as_deref(), Some("c"));
    // Behind the last one comes the first.
    app.with("]");
    assert_eq!(app.viewed().as_deref(), Some("a"));
    app.with("[");
    assert_eq!(app.viewed().as_deref(), Some("c"));
}

#[test]
fn letting_go_opens_the_workspace_that_was_open_before() {
    let mut app = App::with_agents();
    app.driver.click(&row("one"));
    app.driver.click(&row("two"));
    app.asked.take();

    // Fast, so that the list never shows.
    app.hold(CONTROL);
    app.driver.press("ctrl-tab");
    assert!(!app.is_there(&list::recent_row(&key("one"))));
    app.hold(NONE);
    assert_eq!(app.viewed().as_deref(), Some("a"));

    // With the list, on to the other one and back again.
    app.hold(CONTROL);
    app.driver.press("ctrl-tab");
    app.driver.wait(Duration::from_millis(150));
    app.settle();
    assert!(app.is_there(&list::recent_row(&key("one"))));
    app.driver.press("ctrl-tab ctrl-shift-tab");
    app.hold(NONE);
    app.settle();
    assert_eq!(app.viewed().as_deref(), Some("c"));
    assert!(!app.is_there(&list::recent_row(&key("one"))));
}

#[test]
fn switching_can_be_cancelled_before_and_after_the_list_shows() {
    let mut app = App::with_agents();
    app.driver.click(&row("one"));
    app.driver.click(&row("two"));
    app.asked.take();
    for waits in [false, true] {
        app.hold(CONTROL);
        app.driver.press("ctrl-tab");
        if waits {
            app.driver.wait(Duration::from_millis(150));
            assert!(app.is_there(&list::recent_row(&key("one"))));
        }
        app.driver.press("ctrl-escape");
        app.hold(NONE);
        app.settle();
        assert_eq!(app.viewed(), None);
        assert!(!app.is_there(&list::recent_row(&key("one"))));
    }
}

#[test]
fn the_list_knows_what_was_open_before_the_app_started_again() {
    let mut app = App::with_agents();
    for id in ["one", "two"] {
        app.driver.click(&row(id));
    }
    let kept = app.driver.update(|_, cx| {
        let storage = paseo_ui::storage::storage(cx);
        storage.read(paseo_workspaces::RECENT)
    });
    let place = |id: &str| kept.as_ref().unwrap().find(&format!("\"{id}\"")).unwrap();
    assert!(place("two") < place("one"));
}

#[test]
fn the_switcher_opens_from_a_terminal() {
    let mut app = with_terminals(&["t"]);
    app.show("t", granted("t"));
    app.tell(agents());
    app.asked.take();
    // The switcher is for everywhere.
    app.hold(CONTROL);
    app.driver.press("ctrl-tab");
    app.hold(NONE);
    let asked = app.asked.take();
    assert!(asked.contains(&"view c".into()), "{asked:?}");
    assert!(
        !asked.iter().any(|asked| asked.starts_with("type")),
        "{asked:?}"
    );
}

/// How the keys for tabs are held.
const TABS: (&str, &str) = match Keyboard::NATIVE {
    Keyboard::Mac => ("cmd-alt", "cmd-shift"),
    Keyboard::Other => ("alt", "alt-shift"),
};

#[test]
fn keys_go_to_the_tabs_by_number_and_around() {
    let mut app = App::with_agents();
    app.driver.click(&row("one"));
    app.asked.take();
    let mut press = |keys: &str| {
        app.driver.press(keys);
        app.viewed()
    };
    assert_eq!(press(&format!("{}-2", TABS.0)).as_deref(), Some("b"));
    assert_eq!(press(&format!("{}-1", TABS.0)).as_deref(), Some("a"));
    // There is none.
    assert_eq!(press(&format!("{}-3", TABS.0)), None);
    for (key, then) in [("]", "b"), ("]", "a"), ("[", "b"), ("[", "a")] {
        let viewed = press(&format!("{}-{key}", TABS.1));
        assert_eq!(viewed.as_deref(), Some(then), "{key}");
    }
}

#[test]
fn a_key_pins_the_open_workspace() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    let pin = format!("{}-shift-p", HELD.1);
    // None is open.
    app.driver.press(&pin);
    app.driver.click(&row("two"));
    app.asked.take();
    app.driver.press(&pin);
    assert_eq!(app.asked.take(), ["pin two"]);
}

#[test]
fn keys_that_the_person_changed_count() {
    let mut app = App::open_to_archive(&[]);
    app.driver.update(|_, cx| {
        let store = ShortcutStore::of(cx);
        let platform = shortcuts::platform(cx);
        let mut all = store.shortcuts().read(cx).all().iter();
        let own = all.find(|own| own.action == Action::ArchiveWorkspace && own.is_on(platform));
        let id = own.map(|own| own.id);
        let keys = Keys::read("Alt+Z").expect("keys");
        store.choose(id.expect("a shortcut"), &keys, cx);
    });
    app.driver.press(ARCHIVE);
    assert!(app.archived().is_empty());
    app.driver.press("alt-z");
    assert_eq!(app.archived(), ["inspect one", "archive one"]);
}
