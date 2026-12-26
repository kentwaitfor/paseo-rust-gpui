//! The agent profiles of a daemon.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::px;
use paseo_client::directory::Turn;
use paseo_client::providers::Catalog;
use paseo_composer_view::names as composer;
use paseo_profiles_view::names as form;
use paseo_screens::{Told, names};
use paseo_ui::question::{NO, YES};
use paseo_ui::shell::{Asked, Shell};
use serde_json::{Value, json};

use super::new_agents::NEW_AGENT;
use super::settings::{leave_settings, open_settings};
use super::{App, agent, directory, folder, from, host};

impl App {
    /// Opens a chat with an agent whose daemon has these profiles.
    pub(crate) fn with_profiles(profiles: Value) -> Self {
        let mut app = Self::open_chat(Turn::default());
        let provider = |id: &str, model: &str| {
            from(json!({
                "provider": id, "status": "ready", "label": id,
                "models": [{ "provider": id, "id": model, "label": model }],
                "modes": [{ "id": "plan", "label": "Plan" }],
            }))
        };
        let all: Catalog = vec![provider("mock", "small"), provider("other", "large")].into();
        let screens = app.screens.clone();
        app.driver.update(|window, cx| {
            screens.update(cx, |own, cx| {
                own.follow_providers(folder("/"), all.clone(), window, cx);
                own.follow_host_providers(&host(), all, window, cx);
                own.follow_profiles(&host(), Some(from(profiles)), window, cx);
            });
        });
        app
    }

    pub(crate) fn pick_profile(&mut self, id: &str) {
        self.driver.click(&composer::MODEL);
        self.driver.click(&composer::RAIL_PROFILES);
        self.driver.click(&composer::profile(id));
        self.driver.wait(Duration::from_millis(16));
    }

    /// Makes a profile from the model of the agent's own provider.
    fn create_profile(&mut self) {
        self.driver.click(&composer::MODEL);
        let row = composer::model("mock", "small");
        self.driver.hover(&row);
        let create = composer::model_profile("model-create-profile", "mock", "small");
        self.driver.click(&create);
        self.driver.wait(Duration::from_millis(16));
    }
}

fn two_profiles() -> Value {
    json!([
        { "id": "own", "name": "Own", "provider": "mock", "model": "small", "modeId": "plan" },
        { "id": "far", "name": "Far", "provider": "other", "model": "large" },
    ])
}

#[test]
fn a_profile_of_the_same_provider_counts_at_once() {
    let mut app = App::with_profiles(two_profiles());
    app.pick_profile("own");
    let chosen = r#"choose Several([Model("small"), Mode("plan")]) for a"#;
    assert_eq!(app.asked.take(), [chosen]);
    assert!(!app.is_there(&composer::SWITCH));
}

#[test]
fn a_profile_of_another_provider_goes_with_the_next_message() {
    let mut app = App::with_profiles(two_profiles());
    app.pick_profile("far");
    assert_eq!(app.asked.take(), ["options of other"]);
    assert!(app.is_there(&composer::SWITCH));
    assert_eq!(app.model(), "Select model (large)");
}

#[test]
fn a_new_profile_can_be_taken_back() {
    let mut app = App::with_profiles(json!([]));
    app.create_profile();
    let asked = app.asked.take();
    assert_eq!(asked.last().unwrap(), "add profile new");
    let made = app.asked.profile.take().unwrap();
    assert_eq!(
        (&*made.name, made.mode_id.as_deref()),
        ("small", Some("plan"))
    );
    let saved = app.driver.find(&names::PROFILE_SAVED).unwrap();
    assert!(saved.top() > px(72.), "it leaves the tabs free");
    let undo = app.driver.heard(&names::PROFILE_UNDO).unwrap();
    assert_eq!(undo.label.as_deref(), Some("Undo saving profile"));
    app.driver.click(&names::PROFILE_UNDO);
    assert_eq!(app.asked.take(), ["remove profile new"]);
    app.driver.wait(Duration::from_secs(1));
    assert!(!app.is_there(&names::PROFILE_SAVED));
}

#[test]
fn a_profile_that_is_not_kept_shows_why() {
    let mut app = App::with_profiles(json!([]));
    app.asked.is_broken.set(true);
    app.create_profile();
    assert!(!app.is_there(&names::PROFILE_SAVED));
    assert!(app.is_there(&paseo_ui::toast::TOAST));
}

#[test]
fn a_daemon_that_keeps_no_profiles_offers_none() {
    let mut app = App::with_profiles(two_profiles());
    app.follow(Told {
        host: Some("host".into()),
        is_connected: true,
        switches_providers: true,
        directory: directory(vec![agent("a", "one", &json!({}))]),
        ..Told::default()
    });
    app.driver.click(&composer::MODEL);
    assert!(app.is_there(&composer::provider("other")));
    assert!(!app.is_there(&composer::RAIL_PROFILES));
}

#[test]
fn a_profile_is_changed_over_the_chat() {
    let mut app = App::with_profiles(two_profiles());
    app.driver.click(&composer::MODEL);
    let edit = composer::model_profile("model-edit-profile", "mock", "small");
    app.driver.click(&edit);
    app.settle();
    assert!(app.is_there(&form::SHEET) && !app.is_there(&composer::MODEL_LIST));
    app.driver.click(&form::NAME);
    app.driver.type_text("!");
    app.driver.click(&form::SAVE);
    app.settle();
    assert_eq!(app.asked.take().last().unwrap(), "replace profile own");
    assert_eq!(app.asked.profile.take().unwrap().name, "Own!");
    assert!(!app.is_there(&form::SHEET));
}

#[test]
fn a_new_profile_can_be_changed_or_removed_at_once() {
    let mut app = App::with_profiles(json!([]));
    app.create_profile();
    app.driver.click(&names::PROFILE_EDIT);
    app.settle();
    assert!(app.is_there(&form::SHEET) && !app.is_there(&names::PROFILE_SAVED));
    // The daemon tells of it now.
    let made = app.asked.profile.take().unwrap();
    let screens = app.screens.clone();
    app.driver.update(|window, cx| {
        screens.update(cx, |own, cx| {
            own.follow_profiles(&host(), Some(vec![made]), window, cx)
        });
    });
    app.asked.take();
    app.driver.click(&form::SHEET_REMOVE);
    app.settle();
    app.driver.click(&YES);
    app.settle();
    assert_eq!(app.asked.take(), ["remove profile new"]);
    assert!(!app.is_there(&form::SHEET));
}

#[test]
fn closing_the_form_changes_nothing() {
    let mut app = App::with_profiles(json!([]));
    app.create_profile();
    app.driver.click(&names::PROFILE_EDIT);
    app.settle();
    app.asked.take();
    app.driver.click(&form::NAME);
    app.driver.type_text("!");
    app.driver.press("escape");
    app.settle();
    assert!(!app.is_there(&form::SHEET));
    assert!(app.asked.take().is_empty());
}

#[test]
fn all_profiles_are_in_the_settings() {
    // A new agent has the same way there.
    for is_new in [false, true] {
        let mut app = App::with_profiles(two_profiles());
        if is_new {
            app.driver.press(NEW_AGENT);
        }
        let heard = Rc::new(Cell::new(false));
        let told = heard.clone();
        app.driver.update(|window, cx| {
            let shell = window.root::<Shell>().flatten().expect("the shell");
            cx.subscribe(&shell, move |_, asked, _| {
                told.set(matches!(asked, Asked::AgentProfiles));
            })
            .detach();
        });
        app.driver.click(&composer::MODEL);
        app.driver.click(&composer::RAIL_PROFILES);
        app.driver.click(&composer::EDIT_PROFILES);
        assert!(heard.get(), "{is_new}");
    }
}

impl App {
    fn edit_own(&mut self) {
        self.driver.click(&composer::MODEL);
        self.settle();
        let edit = composer::model_profile("model-edit-profile", "mock", "small");
        self.driver.click(&edit);
        self.settle();
        assert!(self.is_there(&form::SHEET));
    }

    /// What the form would keep.
    fn saved_name(&mut self) -> String {
        self.driver.click(&form::SAVE);
        self.settle();
        self.asked.profile.take().expect("a profile").name
    }
}

#[test]
fn a_profile_can_be_changed_again_after_the_settings() {
    let mut app = App::with_profiles(two_profiles());
    app.driver.click(&composer::TEXT);
    app.edit_own();
    open_settings(&mut app);
    assert!(!app.driver.has_focus(&composer::TEXT));
    leave_settings(&mut app);
    app.settle();
    assert!(!app.is_there(&form::SHEET));
    app.edit_own();
    assert_eq!(app.saved_name(), "Own");
}

#[test]
fn who_does_not_remove_a_profile_can_go_on_with_it() {
    let mut app = App::with_profiles(two_profiles());
    app.edit_own();
    app.driver.click(&form::NAME);
    app.driver.type_text("!");
    app.asked.take();
    app.driver.click(&form::SHEET_REMOVE);
    app.settle();
    app.driver.click(&NO);
    app.settle();
    assert!(app.asked.take().is_empty());
    assert_eq!(app.saved_name(), "Own!");
}
