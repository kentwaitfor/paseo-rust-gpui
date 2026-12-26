//! The sheet for adding a project.

use paseo_composer_view::names as composer;
use paseo_screens::{Added, AddsProjects, Answer, Matches, names};
use paseo_ui::names as shell;
use paseo_ui::shortcut::Keyboard;
use paseo_workspaces::adding::{Repository, Wish};
use paseo_workspaces_view::names as list;
use paseo_workspaces_view::new_workspace::names as fields;
use serde_json::{Value, json};

use super::new_workspace::open_page;
use super::{App, Asked, PHONE, WIDE, agents, from, row};

const COMMAND_O: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-o",
    Keyboard::Other => "ctrl-o",
};

impl AddsProjects for Asked {
    fn find_folders(&self, text: &str) -> Answer<Matches<String>> {
        self.note(format!("find {text}"));
        self.answer(Matches {
            found: vec!["/src/alpha".into(), "/src/alphabet".into()],
            problem: None,
        })
    }

    fn find_repositories(&self, text: &str) -> Answer<Matches<Repository>> {
        self.note(format!("find repositories {text}"));
        let (name, address) = ("owner/alpha", "https://example.com/owner/alpha.git");
        let found = Repository::found("r1".into(), name.into(), address.into(), None);
        self.answer(Matches {
            found: vec![found],
            problem: None,
        })
    }

    fn add_project(&self, wish: &Wish) -> Added {
        self.note(match wish {
            Wish::Open { path } => format!("add {path}"),
            Wish::Clone {
                address, location, ..
            } => format!("clone {address} into {location}"),
            Wish::Create { name, location } => format!("create {name} in {location}"),
        });
        let added = from(json!({
            "projectId": "new", "projectDisplayName": "New one", "projectRootPath": "/src/new",
            "projectKind": "git", "projectCustomName": null,
        }));
        let is_broken = self.is_broken.get();
        Box::pin(async move { if is_broken { Err(None) } else { Ok(added) } })
    }
}

#[test]
fn a_project_is_added() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.asked.take();
    app.driver.click(&shell::SIDEBAR_ADD_PROJECT);
    app.settle();
    assert!(app.is_there(&list::ADDING));
    app.driver.type_text("alpha");
    app.settle();
    app.driver.press("down enter");
    app.settle();
    // As the original, it searches for nothing until the user pauses.
    let wanted = ["find ", "find alpha", "add /src/alphabet"];
    assert_eq!(app.asked.take(), wanted);
    assert!(!app.is_there(&list::ADDING));

    // It stays as long as it did not work, and does what it is asked again.
    app.asked.is_broken.set(true);
    app.driver.press(COMMAND_O);
    app.settle();
    app.driver.click(&list::ADDING_NEW_FOLDER);
    app.driver.type_text("beta");
    app.driver.press("enter");
    app.settle();
    assert!(app.is_there(&list::ADDING_PROBLEM));
    app.asked.is_broken.set(false);
    app.driver.click(&list::ADDING_SUBMIT);
    app.settle();
    let asked = app.asked.take();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[0], asked[1]);
    assert!(asked[0].starts_with("create beta in "), "{asked:?}");
    assert!(!app.is_there(&list::ADDING));
}

impl App {
    pub(crate) fn add_beta(&mut self) {
        self.settle();
        self.driver.click(&list::ADDING_NEW_FOLDER);
        self.driver.type_text("beta");
        self.driver.press("enter");
        self.settle();
    }

    /// Where a workspace goes that is made now.
    fn folder(&mut self) -> Value {
        self.driver.click(&composer::CREATE);
        self.source()["path"].clone()
    }
}

#[test]
fn an_added_project_gets_a_new_workspace() {
    let mut app = open_page(WIDE);
    app.driver.click(&row("one"));
    assert!(!app.is_there(&names::NEW_WORKSPACE));
    app.driver.press(COMMAND_O);
    app.add_beta();
    assert!(!app.is_there(&list::ADDING));
    // The daemon has not told of the project with all others yet.
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert_eq!(app.folder(), "/src/new");
}

#[test]
fn the_page_for_a_new_workspace_adds_a_project_too() {
    for size in [WIDE, PHONE] {
        let mut app = open_page(size);
        app.pick(&fields::PROJECT, &fields::ADD_PROJECT);
        assert!(!app.is_there(&fields::ADD_PROJECT));
        assert!(app.is_there(&list::ADDING));
        app.add_beta();
        assert!(!app.is_there(&list::ADDING));
        assert!(app.is_there(&names::NEW_WORKSPACE));
        assert_eq!(app.folder(), "/src/new");
    }
}
