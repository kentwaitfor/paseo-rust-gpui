//! The labels of the workspaces in the list, and the menus that choose and make them.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Entity, px};
use paseo_protocol::{WorkspaceLabelColor, WorkspaceLabelDefinition};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_workspaces::{Access, Assignment, Catalog, HostId, LabelColor, LabelName, WorkspaceKey};
use paseo_workspaces_view::{ListEvent, names};
use sample::{App, look, started};

const ONLINE: Access = Access::Online { has_failed: false };

struct Labels {
    driver: Driver,
    app: Entity<App>,
    own: WorkspaceKey,
}

fn label(name: &str) -> LabelName {
    LabelName::new(name).unwrap()
}

fn row(name: &str) -> Name {
    names::label_choice(&label(name))
}

impl Labels {
    /// A daemon with the labels "Urgent" and "bug", of which the workspace has the first.
    fn open() -> Self {
        Self::open_as("projects")
    }

    fn open_as(name: &str) -> Self {
        let (driver, app) = started(&look(name));
        let own = WorkspaceKey {
            host: HostId("srv_parity".into()),
            id: "w3".into(),
        };
        let mut labels = Self { driver, app, own };
        labels.tell(&["Urgent", "bug"], ONLINE);
        labels.assign(&["urgent"]);
        labels
    }

    fn tell(&mut self, all: &[&str], access: Access) {
        let all: Vec<_> = all
            .iter()
            .map(|name| WorkspaceLabelDefinition {
                name: (*name).into(),
                color: WorkspaceLabelColor::Red,
            })
            .collect();
        let catalog = Catalog::new(&all, access);
        self.app(|app, cx| {
            app.labels = catalog;
            app.show(cx);
        });
    }

    fn assign(&mut self, names: &[&str]) {
        self.app(|app, cx| app.label("w3", names, cx));
    }

    fn app<T>(&mut self, act: impl FnOnce(&mut App, &mut gpui::Context<App>) -> T) -> T {
        let app = self.app.clone();
        let done = self.driver.update(|_, cx| app.update(cx, act));
        self.wait();
        done
    }

    fn wait(&mut self) {
        self.driver.wait(Duration::from_secs(1));
    }

    fn click(&mut self, name: &Name) {
        self.driver.hover(name);
        self.wait();
        self.driver.click(name);
        self.wait();
    }

    fn open_menu(&mut self) {
        self.driver.right_click(&names::row(&self.own));
        self.wait();
        self.click(&names::menu_item("labels", &self.own));
    }

    fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn is_chosen(&mut self, name: &str) -> bool {
        let heard = self.driver.heard(&row(name)).expect(name);
        heard.toggled.expect("it can be chosen") == "True"
    }

    fn problem(&mut self) -> Option<String> {
        self.driver.heard(&names::LABEL_PROBLEM)?.label
    }

    fn asked(&mut self) -> Vec<Assignment> {
        let events = self.app(|app, _| std::mem::take(&mut app.events));
        let asked = events.into_iter().map(|event| match event {
            ListEvent::Label(key, asked) if key.id == "w3" => asked,
            other => panic!("{other:?}"),
        });
        asked.collect()
    }

    fn answer(&mut self, asked: &Assignment, outcome: Result<(), String>) {
        let (app, key) = (self.app.clone(), self.own.clone());
        self.driver.update(|window, cx| {
            let view = app.read(cx).view.clone();
            view.update(cx, |view, cx| {
                view.labelled(&key, asked, outcome, window, cx);
            });
        });
        self.wait();
    }
}

#[test]
fn a_row_shows_its_labels_at_the_end_of_its_second_line() {
    let mut own = Labels::open();
    own.assign(&["urgent", "nowhere", "BUG"]);
    let row = own.driver.find(&names::row(&own.own)).unwrap();
    let mut chip = |name: &str| own.driver.find(&names::label_chip(&label(name)));
    let (urgent, bug) = (chip("Urgent").unwrap(), chip("bug").unwrap());
    assert_eq!(chip("nowhere"), None, "nobody knows its color");
    assert_eq!((urgent.size.height, bug.size.height), (px(16.), px(16.)));
    assert_eq!(bug.left(), urgent.right() + px(8.));
    assert!(row.contains(&urgent.center()) && row.contains(&bug.center()));

    // They stay while the daemon is away.
    own.tell(&["Urgent", "bug"], Access::Offline);
    assert!(own.sees(&names::label_chip(&label("bug"))));
}

#[test]
fn each_press_changes_one_label_and_the_menu_stays() {
    let mut own = Labels::open();
    own.open_menu();
    assert!(own.is_chosen("Urgent") && !own.is_chosen("bug"));
    own.click(&row("Urgent"));
    // Another press on it has to wait for the daemon, and one on another label does not.
    own.click(&row("Urgent"));
    own.click(&row("bug"));
    let asked = own.asked();
    let told: Vec<_> = asked
        .iter()
        .map(|asked| (asked.label.name.as_str(), asked.is_assigned, asked.is_new))
        .collect();
    assert_eq!(told, [("Urgent", false, false), ("bug", true, false)]);
    assert!(own.is_chosen("Urgent"), "until the daemon says so");

    own.answer(&asked[0], Ok(()));
    own.assign(&["bug"]);
    assert!(!own.is_chosen("Urgent") && own.is_chosen("bug"));
    own.click(&row("Urgent"));
    assert_eq!(own.asked().len(), 1);
}

#[test]
fn a_refused_label_says_why_until_the_next_press() {
    let mut own = Labels::open();
    own.open_menu();
    own.click(&row("Urgent"));
    let asked = own.asked().remove(0);
    own.answer(&asked, Err("disk full".into()));
    assert_eq!(own.problem().as_deref(), Some("disk full"));
    assert!(own.is_chosen("Urgent"));
    own.click(&row("Urgent"));
    assert_eq!(own.problem(), None);
}

#[test]
fn a_new_label_gets_a_name_and_a_color() {
    let mut own = Labels::open();
    own.open_menu();
    // The mouse alone does not open it.
    own.driver.hover(&names::CREATE_LABEL);
    own.wait();
    assert!(!own.sees(&names::NEW_LABEL));
    own.click(&names::CREATE_LABEL);
    assert!(own.driver.has_focus(&names::NEW_LABEL));

    own.click(&names::SUBMIT_LABEL);
    assert_eq!(own.asked(), [], "it has no name");
    own.driver.type_text("  Needs   review ");
    own.click(&names::label_swatch(LabelColor::Teal));
    assert_eq!(own.asked(), [], "a color alone makes nothing");
    own.click(&names::SUBMIT_LABEL);
    let asked = own.asked().remove(0);
    assert_eq!(asked.label.name, label("Needs review"));
    assert_eq!(asked.label.color, LabelColor::Teal);
    assert!(asked.is_new && asked.is_assigned);

    // All stays as it was written, to try again.
    own.answer(&asked, Err("disk full".into()));
    assert_eq!(own.problem().as_deref(), Some("disk full"));
    own.click(&names::NEW_LABEL);
    own.driver.press("enter");
    let again = own.asked();
    assert_eq!(again, [asked]);

    own.answer(&again[0], Ok(()));
    assert!(!own.sees(&names::NEW_LABEL));
    assert!(own.sees(&row("Urgent")), "the menu before it is still open");
}

#[test]
fn the_next_new_label_starts_empty() {
    let mut own = Labels::open();
    own.open_menu();
    own.click(&names::CREATE_LABEL);
    own.driver.type_text("Later");
    own.driver.press("escape");
    own.wait();
    assert!(!own.sees(&names::NEW_LABEL) && !own.sees(&row("Urgent")));
    own.open_menu();
    own.click(&names::CREATE_LABEL);
    own.click(&names::SUBMIT_LABEL);
    assert_eq!(own.asked(), []);
}

#[test]
fn nothing_can_be_chosen_without_the_daemon() {
    let mut own = Labels::open();
    own.open_menu();
    own.tell(&["Urgent", "bug"], Access::Unsupported);
    assert!(!own.sees(&row("Urgent")));
    own.click(&names::CREATE_LABEL);
    assert!(!own.sees(&names::NEW_LABEL));

    own.tell(&["Urgent"], Access::Online { has_failed: true });
    assert_eq!(own.problem().as_deref(), Some("Unable to load labels"));
    assert!(own.sees(&row("Urgent")));
}

#[test]
fn a_phone_goes_through_sheets() {
    let mut own = Labels::open_as("projects-phone");
    own.driver.click(&names::kebab(&own.own));
    own.wait();
    own.driver.click(&names::menu_item("labels", &own.own));
    own.wait();
    own.driver.click(&row("bug"));
    assert_eq!(own.asked()[0].label.name, label("bug"));
    own.driver.click(&names::CREATE_LABEL);
    own.wait();
    assert!(!own.sees(&row("bug")));
    own.driver.click(&names::NEW_LABEL);
    own.driver.type_text("Handheld");
    own.driver.click(&names::SUBMIT_LABEL);
    let asked = own.asked().remove(0);
    own.answer(&asked, Ok(()));
    assert!(own.sees(&row("bug")));
}
