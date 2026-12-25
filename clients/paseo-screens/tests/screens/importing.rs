//! Importing a session of a provider.

use paseo_client::directory::{Shown, Workspaces};
use paseo_screens::{Answer, Imported, ImportsSessions, Told};
use paseo_ui::names::Name;
use paseo_ui::question;
use paseo_workspaces::importing::{self, Found, Question, Session, SessionKey};
use paseo_workspaces_view::names as list;
use serde_json::json;

use super::{App, Asked, WIDE, agent, agents, directory, from, row};

impl ImportsSessions for Asked {
    fn list_sessions(&self, question: &Question) -> Answer<Found> {
        self.note(format!("sessions of {}", question.provider));
        let session = Session {
            key: SessionKey {
                provider: question.provider.clone(),
                handle: "s".into(),
            },
            folder: "/".into(),
            title: Some("Sort".into()),
            first_prompt: None,
            last_prompt: None,
            last_activity: Default::default(),
        };
        self.answer(Found {
            sessions: vec![session],
            ..Found::default()
        })
    }

    fn import_session(&self, wish: &importing::Wish) -> Answer<Imported> {
        self.note(format!("import {}", wish.session.handle));
        self.answer(Imported {
            agent: "d".into(),
            folder: wish.folder.clone(),
            workspace: Some("two".into()),
        })
    }

    fn follow_session_providers(&self, folder: Option<Option<&str>>) {
        self.note(format!("providers {folder:?}"));
    }
}

impl App {
    fn show_directory(&mut self, directory: Shown) {
        self.follow(Told {
            host: Some("host".into()),
            is_connected: true,
            sessions: importing::Abilities {
                lists: true,
                searches: true,
                fills_workspaces: true,
            },
            directory,
            ..Told::default()
        });
    }
}

/// Opens the sheet over an empty list, with one session in it.
fn with_sessions() -> App {
    let mut app = App::open(WIDE);
    app.tell(vec![]);
    let without = Shown {
        workspaces: Workspaces::default(),
        ..directory(vec![])
    };
    app.show_directory(without);
    app.asked.take();
    app.driver.click(&list::IMPORT_SESSION);
    app.settle();
    assert_eq!(app.asked.take(), ["providers Some(None)"]);
    let screens = app.screens.clone();
    let entry = json!({ "provider": "mock", "status": "ready", "label": "Mock" });
    let catalog = vec![from(entry)].into();
    app.driver.update(|window, cx| {
        screens.update(cx, |screens, cx| {
            screens.follow_session_providers(None, &catalog, window, cx);
        });
    });
    app.settle();
    assert_eq!(app.asked.take(), ["sessions of mock"]);
    app
}

fn session() -> Name {
    list::importing_session(&SessionKey {
        provider: "mock".into(),
        handle: "s".into(),
    })
}

#[test]
fn an_imported_session_opens_once_its_workspace_is_there() {
    let mut app = with_sessions();
    app.driver.click(&session());
    app.settle();
    assert_eq!(app.asked.take(), ["import s", "providers None", "add /"]);
    assert!(!app.is_there(&list::IMPORTING));
    app.tell(vec![agent("c", "two", &json!({}))]);
    app.tell(vec![
        agent("c", "two", &json!({})),
        agent("d", "two", &json!({})),
    ]);
    assert!(app.asked.take().contains(&"view d".to_owned()));
}

/// The user went to another workspace meanwhile.
#[test]
fn an_imported_session_does_not_take_the_user_away() {
    let mut app = with_sessions();
    app.driver.click(&session());
    app.settle();
    let mut only_one = directory(vec![agent("a", "one", &json!({}))]);
    let one = only_one.workspaces.get("one").cloned();
    let project = only_one.workspaces.project("repo").cloned();
    only_one.workspaces = Workspaces::new(project, one);
    app.show_directory(only_one);
    app.driver.click(&row("one"));
    app.asked.take();
    app.tell(agents());
    let asked = app.asked.take();
    assert!(!asked.iter().any(|asked| asked == "view d"), "{asked:?}");
}

#[test]
fn a_session_that_is_not_imported_stays_in_the_sheet() {
    let mut app = with_sessions();
    app.asked.is_broken.set(true);
    app.driver.click(&session());
    app.settle();
    assert_eq!(app.asked.take(), ["import s"]);
    assert!(app.is_there(&session()));
}
