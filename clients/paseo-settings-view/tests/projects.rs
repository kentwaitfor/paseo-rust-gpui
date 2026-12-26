//! The settings of a project, used without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_settings::project::{SaveProblem, ScriptId};
use paseo_settings_view::{HostPage, Page, Projects, Reach, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::question::{NO, YES};
use paseo_ui::theme::Preference;
use sample::{App, host, project_key, projects, shell};
use serde_json::json;

const WIDE: Size<Pixels> = size(px(1200.), px(1500.));
const PHONE: Size<Pixels> = size(px(390.), px(1800.));
/// The first two are in the file.
const NEW: ScriptId = ScriptId(2);

struct Person {
    driver: Driver,
    app: App,
}

impl Person {
    fn at_list(window: Size<Pixels>) -> Self {
        let mut own = None;
        let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
            let (shell, app) = shell(window, cx);
            own = Some(app);
            shell
        });
        let app = own.expect("it was opened");
        driver.update(|_, cx| {
            app.screen.update(cx, |screen, cx| {
                screen.open(Page::Host(HostPage::Projects), cx);
            });
        });
        Self { driver, app }
    }

    fn at(name: &str) -> Self {
        let mut person = Self::at_list(WIDE);
        person.click(&names::project(&project_key(name)));
        person
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(400));
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn write(&mut self, field: &Name, text: &str) {
        self.click(field);
        self.driver.press("secondary-a");
        self.driver.type_text(text);
    }

    fn text(&mut self, field: &Name) -> Option<String> {
        self.driver.heard(field).and_then(|heard| heard.value)
    }
}

fn setup() -> Name {
    names::project_field("worktree-setup")
}

#[test]
fn what_is_typed_is_saved_with_all_the_rest() {
    let mut person = Person::at("shop");
    person.write(&setup(), "npm ci");
    person.write(
        &names::project_field("metadata-prompt-pull-request"),
        "Short",
    );
    person.click(&names::SAVE_PROJECT);
    assert_eq!(
        person.app.files.config("shop"),
        json!({
            "worktree": { "setup": ["npm ci"], "teardown": "docker compose down" },
            "scripts": {
                "dev": { "type": "service", "command": "npm run dev", "port": 3000 },
                "test": { "command": "npm test" },
            },
            "metadataGeneration": {
                "branchName": { "instructions": "Start with feat/ or fix/" },
                "pullRequest": { "instructions": "Short" },
            },
        })
    );
    // It can be saved again, on top of what was written.
    person.write(&setup(), "make");
    person.click(&names::SAVE_PROJECT);
    assert!(!person.has(&names::STALE));
    assert_eq!(
        person.app.files.config("shop")["worktree"]["setup"],
        json!(["make"])
    );
}

#[test]
fn a_file_that_changed_meanwhile_is_not_overwritten() {
    let mut person = Person::at("shop");
    person.write(&setup(), "npm ci");
    let theirs = json!({ "worktree": { "setup": "make" } });
    person.app.files.write("shop", theirs.clone());
    person.click(&names::SAVE_PROJECT);
    assert!(person.has(&names::STALE));
    // It can't be saved now.
    person.click(&names::SAVE_PROJECT);
    assert_eq!(person.app.files.config("shop"), theirs);
    person.click(&names::problem_action(&names::STALE, 0));
    assert!(!person.has(&names::STALE));
    assert_eq!(person.text(&setup()).as_deref(), Some("make"));
}

#[test]
fn a_file_that_was_not_written_can_be_tried_again() {
    let mut person = Person::at("shop");
    person.write(&setup(), "make");
    person.app.files.refusal.set(Some(SaveProblem::Failed));
    person.click(&names::SAVE_PROJECT);
    assert!(person.has(&names::NOT_SAVED));
    assert_eq!(person.text(&setup()).as_deref(), Some("make"));
    person.click(&names::problem_action(&names::NOT_SAVED, 0));
    assert!(!person.has(&names::NOT_SAVED));
    assert_eq!(
        person.app.files.config("shop")["worktree"]["setup"],
        json!(["make"])
    );
}

#[test]
fn a_new_script_needs_a_name_and_a_command() {
    let mut person = Person::at("blank");
    let first = ScriptId(0);
    person.click(&names::ADD_SCRIPT);
    let problem = names::field_problem(&names::SCRIPT_NAME);
    assert!(!person.has(&problem));
    person.click(&names::SCRIPT_SAVE);
    assert!(person.has(&problem));
    assert!(person.has(&names::field_problem(&names::SCRIPT_COMMAND)));

    person.write(&names::SCRIPT_NAME, "dev");
    assert!(!person.has(&problem));
    person.write(&names::SCRIPT_COMMAND, "npm run dev");
    person.click(&names::SCRIPT_SERVICE);
    person.click(&names::SCRIPT_SAVE);
    assert!(!person.has(&names::SCRIPT_SAVE));
    assert!(person.has(&names::script(first)));
    person.click(&names::SAVE_PROJECT);
    let written = json!({ "scripts": { "dev": { "type": "service", "command": "npm run dev" } } });
    assert_eq!(person.app.files.config("blank"), written);
}

#[test]
fn cancelling_takes_away_only_a_script_with_nothing_in_it() {
    let mut person = Person::at("shop");
    person.click(&names::ADD_SCRIPT);
    assert!(person.has(&names::script(NEW)));
    person.click(&names::SCRIPT_CANCEL);
    assert!(!person.has(&names::script(NEW)));

    // As in Paseo, what was typed stays.
    person.click(&names::text("test"));
    person.write(&names::SCRIPT_NAME, "check");
    person.click(&names::SCRIPT_CANCEL);
    assert!(person.has(&names::text("check")));
}

#[test]
fn a_script_is_removed_after_a_question() {
    let mut person = Person::at("shop");
    let second = ScriptId(1);
    for (answer, stays) in [(NO, true), (YES, false)] {
        person.click(&names::script_menu(second));
        person.click(&names::remove_script(second));
        person.click(&answer);
        assert_eq!(person.has(&names::script(second)), stays);
    }
    person.click(&names::SAVE_PROJECT);
    let scripts = &person.app.files.config("shop")["scripts"];
    assert_eq!(scripts.as_object().expect("scripts").len(), 1);
}

#[test]
fn a_broken_file_can_be_read_again() {
    let mut person = Person::at("broken");
    let problem = Name::new("invalid-callout");
    assert!(person.has(&problem));
    assert!(!person.has(&names::SAVE_PROJECT));
    person.app.files.write("broken", json!({}));
    person.click(&names::problem_action(&problem, 0));
    assert!(!person.has(&problem));
    assert!(person.has(&names::SAVE_PROJECT));
}

#[test]
fn a_project_of_a_host_that_is_away_cannot_be_changed() {
    let mut person = Person::at("shop");
    let screen = person.app.screen.clone();
    person.driver.update(|_, cx| {
        screen.update(cx, |screen, cx| {
            let mut away = host(true);
            away.reach = Reach::Offline;
            screen.set_host(Some(away), cx);
        });
    });
    assert!(!person.has(&names::SAVE_PROJECT));
    person.click(&names::PROJECT_LEAVE);
    assert!(person.has(&names::PROJECTS));
}

#[test]
fn the_list_says_when_there_is_nothing() {
    let mut person = Person::at_list(PHONE);
    let screen = person.app.screen.clone();
    let mut show = |projects: Projects| {
        person.driver.update(|_, cx| {
            screen.update(cx, |screen, cx| screen.set_projects(projects, cx));
        });
        [
            person.has(&names::text("No projects yet")),
            person.has(&names::PROJECT_PROBLEM),
        ]
    };
    let problem = Some("Couldn't load projects".into());
    let loading = Projects {
        is_loading: true,
        ..Projects::default()
    };
    assert_eq!(show(loading), [false, false]);
    assert_eq!(show(Projects::default()), [true, false]);
    assert_eq!(
        show(Projects {
            problem,
            ..projects()
        }),
        [false, true]
    );
}

#[test]
fn a_phone_goes_back_to_the_list() {
    let mut person = Person::at_list(PHONE);
    let row = names::project(&project_key("shop"));
    person.click(&row);
    assert!(!person.has(&row));
    person.click(&Name::new("header-back-button"));
    assert!(person.has(&row));
}

#[test]
fn a_project_gets_a_name_of_its_own() {
    let mut person = Person::at("shop");
    person.click(&names::EDIT_PROJECT);
    // Nothing is new yet.
    person.click(&names::SAVE_PROJECT_NAME);
    assert!(person.app.files.renamed.borrow().is_empty());

    let problem = names::field_problem(&names::PROJECT_NAME);
    person.write(&names::PROJECT_NAME, "taken");
    person.click(&names::SAVE_PROJECT_NAME);
    assert!(person.has(&problem));
    person.write(&names::PROJECT_NAME, " Store ");
    assert!(!person.has(&problem));
    person.click(&names::SAVE_PROJECT_NAME);
    assert!(!person.has(&names::PROJECT_SHEET));
    let renamed = person.app.files.renamed.borrow().clone();
    assert_eq!(renamed, [("shop".into(), Some("Store".into()))]);
}

#[test]
fn a_project_gets_the_icon_of_a_website() {
    let mut person = Person::at("shop");
    person.click(&names::EDIT_PROJECT);
    let problem = names::field_problem(&names::PROJECT_ICON);
    person.write(&names::PROJECT_NAME, "Store");
    person.write(&names::PROJECT_ICON_ADDRESS, "https://example.org");
    person.click(&names::SAVE_PROJECT_NAME);
    assert!(person.has(&problem));
    // Nothing was changed yet.
    assert!(person.app.files.renamed.borrow().is_empty());
    person.write(&names::PROJECT_ICON_ADDRESS, " https://example.com ");
    assert!(!person.has(&problem));
    person.click(&names::SAVE_PROJECT_NAME);
    assert!(!person.has(&names::PROJECT_SHEET));
    let set = person.app.files.icons.borrow().clone();
    assert_eq!(set, [("shop".into(), Some(sample::ICON.into()))]);
    assert_eq!(person.app.files.renamed.borrow().len(), 1);
}

#[test]
fn an_own_icon_can_go_away_again() {
    let mut person = Person::at("shop");
    person.click(&names::EDIT_PROJECT);
    person.write(&names::PROJECT_ICON_ADDRESS, "https://example.com");
    person.click(&names::AUTOMATIC_PROJECT_ICON);
    assert!(!person.has(&names::AUTOMATIC_PROJECT_ICON));
    person.click(&names::SAVE_PROJECT_NAME);
    let set = person.app.files.icons.borrow().clone();
    assert_eq!(set, [("shop".into(), None)]);
    assert!(person.app.files.renamed.borrow().is_empty());
}

#[test]
fn a_host_that_takes_no_icons_has_no_field_for_one() {
    let mut person = Person::at_list(WIDE);
    let screen = person.app.screen.clone();
    person.driver.update(|_, cx| {
        let projects = Projects {
            takes_icons: false,
            ..projects()
        };
        screen.update(cx, |screen, cx| screen.set_projects(projects, cx));
    });
    person.click(&names::project(&project_key("shop")));
    person.click(&names::EDIT_PROJECT);
    assert!(person.has(&names::PROJECT_NAME));
    assert!(!person.has(&names::CHOOSE_PROJECT_ICON));
}

#[test]
fn something_else_can_open_a_project() {
    let mut person = Person::at_list(WIDE);
    let screen = person.app.screen.clone();
    person.driver.update(|_, cx| {
        screen.update(cx, |screen, cx| screen.open_project("shop", cx));
    });
    assert!(person.has(&names::SAVE_PROJECT));
}

#[test]
fn a_project_is_read_when_it_becomes_known() {
    let mut person = Person::at_list(WIDE);
    let screen = person.app.screen.clone();
    person.driver.update(|_, cx| {
        screen.update(cx, |screen, cx| {
            screen.set_projects(Projects::default(), cx);
            screen.open_project("shop", cx);
        });
    });
    assert!(!person.has(&names::SAVE_PROJECT));
    person.driver.update(|_, cx| {
        screen.update(cx, |screen, cx| screen.set_projects(projects(), cx));
    });
    person.driver.wait(Duration::ZERO);
    assert!(person.has(&names::SAVE_PROJECT));
}
