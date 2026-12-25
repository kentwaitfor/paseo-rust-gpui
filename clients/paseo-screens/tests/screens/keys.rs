//! The shortcuts for the workspaces and their tabs.

use std::time::Duration;

use gpui::{Modifiers, ModifiersChangedEvent, PlatformInput};
use paseo_client::directory::{Agents, Workspaces};
use paseo_command_center_view::names as center;
use paseo_protocol::CreationSnapshotWorkspace;
use paseo_screens::Told;
use paseo_shortcuts::{Action, Keys};
use paseo_ui::names::Name;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::shortcuts::{ShortcutStore, platform};
use paseo_ui::toast::TOAST;
use paseo_workspaces::{
    Abilities as WorkspaceAbilities, GroupKey, HostId, ProjectKey, WorkspaceKey,
};
use paseo_workspaces_view::names as list;
use serde_json::json;

use super::workspace_archives::ARCHIVE;
use super::{App, TIME, WIDE, agent, agents, directory, granted, row, with_terminals};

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

/// The one that pins, which has no other keys on a Mac.
const PIN: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-shift-p",
    Keyboard::Other => "ctrl-shift-p",
};

fn pinned(is_pinned: bool) -> Told {
    let mut directory = directory(agents());
    if is_pinned {
        let own = directory.workspaces.get("one").expect("it is there");
        let own = CreationSnapshotWorkspace {
            pinned_at: Some(Some(TIME.into())),
            ..own.clone()
        };
        let other = directory.workspaces.get("two").expect("it is there");
        let project = directory.workspaces.project("repo").expect("it is there");
        directory.workspaces = Workspaces::new([project.clone()], [own, other.clone()]);
    }
    Told {
        host: Some("host".into()),
        is_connected: true,
        workspaces: WorkspaceAbilities {
            pins: true,
            marks_unread: true,
            ..WorkspaceAbilities::default()
        },
        directory,
        ..Told::default()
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
        let platform = platform(cx);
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

#[test]
fn a_key_pins_the_open_workspace_also_if_its_place_is_closed() {
    let mut app = App::open(WIDE);
    app.follow(pinned(false));
    app.driver.press(PIN);
    assert!(app.asked.take().is_empty(), "none is open");
    app.driver.click(&row("one"));
    app.asked.take();
    app.driver.press(PIN);
    assert_eq!(app.asked.take(), ["pin one"]);
    app.settle();
    app.follow(pinned(true));
    assert!(app.is_there(&list::PINNED));
    app.driver.click(&list::PINNED_HEADER);
    app.driver.press(PIN);
    assert_eq!(app.asked.take(), ["unpin one"]);

    // A daemon without pins.
    app.settle();
    app.tell(agents());
    app.driver.press(PIN);
    assert!(app.asked.take().is_empty());
}

#[test]
fn a_pin_that_is_refused_says_why_and_can_be_tried_again() {
    let mut app = App::open(WIDE);
    app.follow(pinned(false));
    app.driver.click(&row("one"));
    app.asked.take();
    app.asked.is_broken.set(true);
    app.driver.press(PIN);
    app.driver.wait(Duration::from_millis(16));
    let toast = app.driver.heard(&TOAST).and_then(|toast| toast.label);
    assert!(toast.unwrap_or_default().contains("too long"));
    app.asked.is_broken.set(false);
    app.driver.press(PIN);
    assert_eq!(app.asked.take(), ["pin one", "pin one"]);
}

/// Only seven are to see, and the open one if it is another.
#[test]
fn keys_also_reach_what_waits_behind_show_more() {
    let ids: Vec<_> = (1..=12).map(|number| format!("w{number}")).collect();
    let mut told = pinned(false);
    let own = told.directory.workspaces.get("one").expect("it is there");
    let project = told.directory.workspaces.project("repo");
    let project = project.expect("it is there").clone();
    let workspaces = ids.iter().map(|id| CreationSnapshotWorkspace {
        id: id.clone(),
        name: id.clone(),
        ..own.clone()
    });
    let workspaces: Vec<_> = workspaces.collect();
    told.directory.workspaces = Workspaces::new([project], workspaces);
    let agents = ids.iter().map(|id| agent(id, id, &json!({})));
    told.directory.agents = agents.collect::<Agents>();
    let mut app = App::open(WIDE);
    app.follow(told);

    app.with("1");
    let mut order = vec![app.viewed().expect("the first one")];
    for _ in 1..12 {
        app.with("]");
        order.push(app.viewed().expect("the next one"));
        let shown = ids.iter().filter(|id| app.is_there(&row(id))).count();
        assert_eq!(shown, if order.len() > 7 { 8 } else { 7 }, "{order:?}");
    }
    let mut all = order.clone();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 12, "{order:?}");
    app.with("]");
    assert_eq!(app.viewed().as_ref(), Some(&order[0]));
    app.with("[");
    assert_eq!(app.viewed().as_ref(), Some(&order[11]));
    app.with("9");
    assert_eq!(app.viewed().as_ref(), Some(&order[8]));
}

#[test]
fn a_workspace_that_goes_while_the_list_shows_is_not_opened() {
    let mut app = App::with_agents();
    app.driver.click(&row("two"));
    app.driver.click(&row("one"));
    app.asked.take();
    app.hold(CONTROL);
    app.driver.press("ctrl-tab");
    app.driver.wait(Duration::from_millis(150));
    assert!(app.is_there(&list::recent_row(&key("two"))));
    let mut directory = directory(agents());
    let own = directory.workspaces.get("one").expect("it is there");
    let project = directory.workspaces.project("repo").expect("it is there");
    directory.workspaces = Workspaces::new([project.clone()], [own.clone()]);
    app.follow(Told {
        host: Some("host".into()),
        is_connected: true,
        directory,
        ..Told::default()
    });
    app.hold(NONE);
    app.settle();
    assert_eq!(app.viewed(), None);
    assert!(!app.is_there(&list::recent_row(&key("two"))));
}

#[test]
fn a_letter_that_opens_the_command_center_is_written_in_it() {
    let mut app = App::with_agents();
    // The page for a new workspace has a field that would get the letter.
    app.driver.click(&row("one"));
    app.driver.update(|_, cx| {
        let on = platform(cx);
        let store = ShortcutStore::of(cx);
        let id = {
            let shortcuts = store.shortcuts().read(cx);
            let mut all = shortcuts.all().iter();
            let own = all.find(|own| own.action == Action::ToggleCommandCenter && own.is_on(on));
            own.expect("a shortcut").id
        };
        store.choose(id, &Keys::read("J").expect("a key"), cx);
    });
    app.driver.press("j");
    assert!(app.is_there(&center::PANEL));
    app.driver.press("j");
    app.settle();
    assert!(app.is_there(&center::PANEL));
    let written = app
        .driver
        .heard(&center::INPUT)
        .and_then(|field| field.value);
    assert_eq!(written.as_deref(), Some("j"));
    app.driver.press("escape");
    app.settle();
    assert!(!app.is_there(&center::PANEL));
    app.driver.press("j");
    assert!(app.is_there(&center::PANEL));
}

/// The list shows only what the user filters, and what is open can still be used.
#[test]
fn what_the_list_hides_can_still_be_copied_and_renamed() {
    let mut app = App::with_agents();
    app.driver.click(&row("one"));
    app.driver
        .click(&list::group_header(&GroupKey::Project(ProjectKey(
            r#"["host","repo"]"#.into(),
        ))));
    app.settle();
    for (typed, id) in [
        ("copy workspace path", "workspace:workspace:copy-path"),
        ("rename workspace", "workspace:workspace:rename"),
    ] {
        app.with("k");
        app.driver.type_text(typed);
        app.settle();
        app.driver.click(&Name::of("command-center-entry", id));
        app.settle();
    }
    assert_eq!(app.copied().as_deref(), Some("/"));
    assert!(app.is_there(&list::rename_sheet(&key("one"))));
}
