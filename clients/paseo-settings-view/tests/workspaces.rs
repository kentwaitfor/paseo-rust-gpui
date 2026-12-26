//! The page about the workspaces of a host, used without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_composer_view::names as composer;
use paseo_settings::host::{Change, HostSettings, Metadata, OwnModel};
use paseo_settings_view::{HostPage, Page, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use sample::{App, shell};
use serde_json::json;

const WIDE: Size<Pixels> = size(px(1200.), px(1500.));

struct Person {
    driver: Driver,
    app: App,
}

impl Person {
    /// `instructions` are none for a daemon that knows none.
    fn new(instructions: Option<&str>) -> Self {
        let mut own = None;
        let mut driver = Driver::open(WIDE, Preference::Auto, |window, cx| {
            let (shell, app) = shell(window, cx);
            own = Some(app);
            shell
        });
        let app = own.expect("it was opened");
        let settings = HostSettings {
            metadata: Some(Metadata {
                model: None,
                instructions: instructions.map(Into::into),
            }),
            ..HostSettings::default()
        };
        driver.update(|_, cx| {
            app.screen.update(cx, |screen, cx| {
                screen.open(Page::Host(HostPage::Workspaces), cx);
                screen.set_host_settings(settings, cx);
            });
        });
        Self { driver, app }
    }

    fn choose(&mut self, model: Option<OwnModel>) {
        let metadata = Metadata {
            model,
            instructions: None,
        };
        let settings = HostSettings {
            metadata: Some(metadata),
            ..HostSettings::default()
        };
        let screen = self.app.screen.clone();
        self.driver.update(|_, cx| {
            screen.update(cx, |screen, cx| screen.set_host_settings(settings, cx));
        });
    }

    fn tell_providers(&mut self) {
        let entries = json!([{
            "provider": "echo", "status": "ready", "enabled": true, "label": "Echo",
            "models": [
                { "provider": "echo", "id": "a", "label": "Echo A", "isDefault": true },
                { "provider": "echo", "id": "b", "label": "Echo B" },
            ],
        }]);
        let catalog = serde_json::from_value(entries).unwrap();
        let screen = self.app.screen.clone();
        self.driver.update(|_, cx| {
            screen.update(cx, |screen, cx| screen.set_catalog(&catalog, cx));
        });
    }

    fn label(&mut self) -> Option<String> {
        self.driver
            .heard(&composer::MODEL)
            .and_then(|heard| heard.label)
            .map(|label| label.to_string())
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(400));
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn changes(&self) -> Vec<Change> {
        self.app.settings.changes.take()
    }
}

#[test]
fn merged_workspaces_are_archived() {
    let mut person = Person::new(None);
    person.click(&names::ARCHIVE_MERGED);
    assert_eq!(person.changes(), [Change::ArchiveMerged(true)]);
    // Older daemons know no instructions.
    assert!(!person.has(&names::INSTRUCTIONS_ROW));
}

#[test]
fn the_texts_get_instructions() {
    let mut person = Person::new(Some("Be brief.\nUse no emoji."));
    let row = person.driver.heard(&names::INSTRUCTIONS_ROW);
    let spoken = row.and_then(|row| row.label);
    let spoken = spoken.expect("a label");
    assert_eq!(spoken, "Instructions, Be brief. Use no emoji.");
    person.click(&names::INSTRUCTIONS_ROW);
    // A space more is no change. The field has the keyboard.
    person.driver.press("secondary-a");
    person.driver.type_text("Be brief.\nUse no emoji. ");
    person.click(&names::SAVE_INSTRUCTIONS);
    assert_eq!(person.changes(), []);
    person.driver.type_text("Be kind. ");
    person.click(&names::SAVE_INSTRUCTIONS);
    let text = "Be brief.\nUse no emoji. Be kind.".into();
    assert_eq!(person.changes(), [Change::MetadataInstructions(text)]);
    assert!(!person.has(&names::INSTRUCTIONS_SHEET));
}

#[test]
fn a_failure_stays_until_something_else_is_typed() {
    let mut person = Person::new(Some(""));
    person.click(&names::INSTRUCTIONS_ROW);
    person.driver.type_text("Be brief.");
    person.app.settings.refusal.set(Some("There is no room"));
    person.click(&names::SAVE_INSTRUCTIONS);
    assert!(person.has(&names::INSTRUCTIONS_PROBLEM));
    // The button took the keyboard.
    person.click(&names::INSTRUCTIONS);
    person.driver.type_text("!");
    person.driver.wait(Duration::from_millis(100));
    assert!(!person.has(&names::INSTRUCTIONS_PROBLEM));
}

fn echo(model: &str) -> OwnModel {
    OwnModel {
        provider: "echo".into(),
        model: model.into(),
    }
}

#[test]
fn a_person_chooses_the_model_that_writes() {
    let mut person = Person::new(None);
    person.tell_providers();
    assert!(!person.has(&composer::MODEL));
    // Nothing is saved before there is a model.
    person.click(&names::metadata_mode("preferred"));
    assert_eq!(person.changes(), []);
    assert_eq!(person.label().unwrap(), "Select model (Select model)");
    person.click(&composer::MODEL);
    person.click(&composer::model("echo", "b"));
    assert_eq!(person.changes(), [Change::MetadataModel(Some(echo("b")))]);
    person.choose(Some(echo("b")));
    assert_eq!(person.label().unwrap(), "Select model (Echo B)");
    person.click(&names::metadata_mode("automatic"));
    assert_eq!(person.changes(), [Change::MetadataModel(None)]);
    assert!(!person.has(&composer::MODEL));
    person.choose(None);
    assert!(!person.has(&composer::MODEL));
}

#[test]
fn a_refused_choice_is_taken_back() {
    let mut person = Person::new(None);
    person.choose(Some(echo("a")));
    person.app.settings.refusal.set(Some("There is no room"));
    person.click(&names::metadata_mode("automatic"));
    assert_eq!(person.changes(), []);
    assert!(person.has(&composer::MODEL));
}
