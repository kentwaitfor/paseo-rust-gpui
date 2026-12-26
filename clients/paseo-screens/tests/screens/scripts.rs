//! Starting, stopping and seeing the scripts of a workspace.

use std::time::Duration;

use paseo_client::directory::{Shown, Workspaces};
use paseo_screens::{Told, names};
use paseo_ui::names::Name;
use paseo_ui::toast::TOAST;
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

use super::{App, directory, from, granted, terminal, wanted, with_terminals};

/// All workspaces have these scripts.
fn with(scripts: &Value) -> Shown {
    let mut shown = directory(vec![]);
    let all = std::mem::take(&mut shown.workspaces);
    let own = all.iter().cloned().map(|mut own| {
        own.scripts = from(scripts.clone());
        own
    });
    shown.workspaces = Workspaces::new(all.projects().cloned(), own);
    shown
}

pub(super) fn script(name: &str, lifecycle: &str) -> Value {
    json!({
        "scriptName": name, "type": "service", "hostname": "h", "port": 3000,
        "lifecycle": lifecycle, "health": null, "terminalId": "run",
    })
}

/// The menu with the scripts of the open workspace, which has no tabs.
fn with_scripts(scripts: &Value) -> App {
    let mut app = with_terminals(&[]);
    app.tell_scripts(scripts);
    app.driver.click(&list::SCRIPTS_BUTTON);
    app
}

impl App {
    pub(super) fn tell_scripts(&mut self, scripts: &Value) {
        self.follow(Told {
            host: Some("host".into()),
            is_connected: true,
            terminals: super::ALL,
            url_host: Some("127.0.0.1".into()),
            directory: with(scripts),
            ..Told::default()
        });
    }

    pub fn press_script(&mut self, button: &str) {
        self.driver.click(&list::script_button(button, "web"));
        self.driver.wait(Duration::ZERO);
    }
}

#[test]
fn a_script_that_starts_is_to_see() {
    let mut app = with_scripts(&json!([script("web", "stopped")]));
    app.press_script("start");
    assert_eq!(wanted(&app), ["start web in one"]);
    assert!(app.is_there(&terminal("run")));
    // The daemon may tell something else before the list with its terminal.
    app.tell_scripts(&json!([script("web", "running")]));
    assert!(app.is_there(&terminal("run")));
    assert!(!app.is_there(&list::script_button("view", "web")));
    app.list("one", &["run", "t"]);
    assert!(app.is_there(&terminal("run")));
    app.driver
        .click(&Name::new("workspace-scripts-menu-backdrop"));
    app.driver.click(&terminal("t"));
    app.show("t", granted("t"));
    assert!(!app.is_there(&names::TERMINAL_LOADING));
    app.driver.click(&list::SCRIPTS_BUTTON);
    app.press_script("view");
    // This one is to see again, and still waits for the daemon.
    assert!(app.is_there(&names::TERMINAL_LOADING));
    app.list("one", &["t"]);
    assert!(!app.is_there(&terminal("run")));
}

#[test]
fn a_script_restarts_once_it_has_stopped() {
    let running = json!([script("web", "running")]);
    let mut app = with_scripts(&running);
    app.press_script("restart");
    assert_eq!(wanted(&app), ["stop web in run"]);
    app.tell_scripts(&running);
    assert!(wanted(&app).is_empty());
    app.tell_scripts(&json!([script("web", "stopped")]));
    assert_eq!(wanted(&app), ["start web in one"]);
    app.tell_scripts(&json!([script("web", "stopped")]));
    assert!(wanted(&app).is_empty(), "only once");
}

#[test]
fn a_script_that_can_t_be_stopped_does_not_restart() {
    let mut app = with_scripts(&json!([script("web", "running")]));
    app.asked.is_broken.set(true);
    app.press_script("restart");
    app.driver.wait(Duration::ZERO);
    assert!(app.is_there(&TOAST));
    app.asked.is_broken.set(false);
    app.asked.take();
    app.tell_scripts(&json!([script("web", "stopped")]));
    assert!(wanted(&app).is_empty());
}

#[test]
fn the_address_of_a_service_can_be_copied() {
    let mut app = with_scripts(&json!([script("web", "running")]));
    app.press_script("copy");
    let copied = app.driver.update(|_, cx| cx.read_from_clipboard());
    let copied = copied.and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("http://localhost:3000"));
    assert!(app.is_there(&TOAST));
    assert!(!app.is_there(&list::SCRIPTS_MENU));
}
