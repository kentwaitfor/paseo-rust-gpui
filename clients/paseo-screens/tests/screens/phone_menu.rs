//! What the menu in the header has besides the usual in a narrow window.

use std::time::Duration;

use paseo_screens::Told;
use paseo_terminal::profiles::Profile;
use paseo_ui::menu::BACK;
use paseo_ui::names::{self as shell, Name};
use paseo_ui::shell::Shell;
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

use super::archiving::{archived, close_agent, gone, there, with_agents};
use super::scripts::script;
use super::{App, PHONE, WIDE, agents, directory_in, row, wanted, with_terminals};

fn on_a_phone(scripts: &Value) -> App {
    let mut app = with_terminals(&["t"]);
    app.tell_scripts(scripts);
    app.driver.resize(PHONE);
    app.asked.take();
    app
}

impl App {
    fn open_phone_menu(&mut self) {
        self.driver.click(&list::HEADER_MENU_BUTTON);
        self.driver.wait(Duration::from_millis(400));
    }

    /// iOS lets the sheet go first.
    fn take_from_phone_menu(&mut self, item: &Name) {
        self.driver.click(item);
        self.driver.wait(Duration::from_millis(400));
    }

    fn label_of(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }
}

#[test]
fn a_wide_window_has_only_the_usual_in_the_menu() {
    let mut app = with_terminals(&["t"]);
    app.driver.click(&list::HEADER_MENU_BUTTON);
    assert!(app.is_there(&list::COPY_FOLDER));
    for item in [
        list::HEADER_REOPEN,
        list::HEADER_ARCHIVE,
        list::HEADER_EDIT_PROFILES,
    ] {
        assert!(!app.is_there(&item));
    }
}

#[test]
fn the_scripts_have_pages_in_the_menu() {
    let mut app = on_a_phone(&json!([script("web", "stopped"), script("db", "running")]));
    app.open_phone_menu();
    app.driver.click(&list::HEADER_SCRIPTS);
    let web = list::script_row("web");
    app.driver.click(&list::script_row("db"));
    assert!(!app.is_there(&web));
    app.driver.click(&BACK);

    app.take_from_phone_menu(&web);
    assert_eq!(wanted(&app), ["start web in one"]);
    assert!(!app.is_there(&web));
}

#[test]
fn the_page_of_a_script_stays_when_the_script_stops() {
    let mut app = on_a_phone(&json!([script("web", "running")]));
    app.open_phone_menu();
    app.driver.click(&list::HEADER_SCRIPTS);
    app.driver.click(&list::script_row("web"));
    app.take_from_phone_menu(&list::script_action("web", "stop"));
    assert_eq!(wanted(&app), ["stop web in run"]);

    app.tell_scripts(&json!([script("web", "stopped")]));
    app.take_from_phone_menu(&list::script_action("web", "run"));
    assert_eq!(wanted(&app), ["start web in one"]);
    assert!(!app.is_there(&BACK));
}

#[test]
fn the_button_tells_that_a_service_is_not_well() {
    let mut app = on_a_phone(&json!([script("web", "running")]));
    let label = app.label_of(&list::HEADER_MENU_BUTTON);
    assert_eq!(label.as_deref(), Some("Workspace actions"));
    assert!(!app.is_there(&list::HEADER_ATTENTION));

    let mut own = script("web", "running");
    own["health"] = "unhealthy".into();
    app.tell_scripts(&json!([own]));
    let label = app.label_of(&list::HEADER_MENU_BUTTON);
    let expected = "Workspace actions, a service is unhealthy";
    assert_eq!(label.as_deref(), Some(expected));
    assert!(app.is_there(&list::HEADER_ATTENTION));
}

#[test]
fn the_focus_mode_ends_from_the_menu() {
    let mut app = on_a_phone(&json!([]));
    app.open_phone_menu();
    assert!(!app.is_there(&list::HEADER_SCRIPTS));
    assert!(!app.is_there(&list::HEADER_EXIT_FOCUS));
    app.driver.press("escape");
    app.driver.wait(Duration::from_millis(400));

    let has_focus_mode = |app: &mut App| {
        app.driver.update(|window, cx| {
            let shell = window.root::<Shell>().flatten().expect("the shell");
            shell.read(cx).wants_focus_mode()
        })
    };
    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("the shell");
        shell.update(cx, |shell, cx| shell.toggle_focus_mode(cx));
    });
    assert!(has_focus_mode(&mut app));
    app.open_phone_menu();
    app.take_from_phone_menu(&list::HEADER_EXIT_FOCUS);
    assert!(!has_focus_mode(&mut app));
}

#[test]
fn a_closed_tab_comes_back() {
    let mut app = with_agents(["a", "b"].map(there).to_vec());
    app.driver.resize(PHONE);
    app.open_phone_menu();
    // Nothing was closed yet, so nothing happens.
    app.driver.click(&list::HEADER_REOPEN);
    assert!(app.is_there(&list::HEADER_REOPEN));

    let mut app = with_agents(["a", "b"].map(there).to_vec());
    close_agent(&mut app, "a");
    app.tell(vec![gone("a"), there("b")]);
    app.driver.resize(PHONE);
    app.asked.take();
    app.open_phone_menu();
    app.take_from_phone_menu(&list::HEADER_REOPEN);
    assert_eq!(archived(&app), ["bring back a"]);
}

#[test]
fn the_workspace_is_archived_from_the_menu() {
    let mut app = App::open(WIDE);
    app.asked.losses.replace(Some(vec![]));
    app.tell_all_of(directory_in("/plain", agents(), &["one", "two"]));
    app.driver.click(&row("one"));
    app.driver.resize(PHONE);
    app.asked.take();
    app.open_phone_menu();
    app.take_from_phone_menu(&list::HEADER_ARCHIVE);
    let told = app.asked.take();
    assert!(told.contains(&"archive one".into()), "{told:?}");
}

#[test]
fn a_profile_starts_from_the_menu() {
    let mut app = App::open(WIDE);
    app.follow(Told {
        profiles: Profile::all(None),
        ..App::told(vec![], true)
    });
    app.driver.click(&row("one"));
    app.list("one", &["t"]);
    app.driver.resize(PHONE);
    app.asked.take();
    app.open_phone_menu();
    app.take_from_phone_menu(&list::header_profile("claude"));
    let told = wanted(&app);
    assert!(
        matches!(&told[..], [one] if one.starts_with("create in one: ")),
        "{told:?}"
    );
}

#[test]
fn the_buttons_of_the_header_touch_each_other() {
    let mut app = on_a_phone(&json!([]));
    let list = app.place(&list::SWITCHER_BUTTON);
    let menu = app.place(&list::HEADER_MENU_BUTTON);
    let explorer = app.place(&shell::EXPLORER_TOGGLE);
    assert_eq!(list.right(), menu.left());
    assert_eq!(menu.right(), explorer.left());
}
