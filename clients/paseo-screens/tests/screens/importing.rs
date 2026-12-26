//! Importing a session of a provider.

use paseo_client::directory::{Shown, Workspaces};
use paseo_screens::{Answer, Imported, ImportsSessions, Told};
use paseo_ui::names::Name;
use paseo_workspaces::importing::{self, Found, Home, Question, Session, SessionKey};
use paseo_workspaces_view::names as list;
use serde_json::json;

use super::hosts::SECOND;
use super::large_box::write_lines;
use super::new_agents::NEW_AGENT;
use super::new_workspace::{open_page, told};
use super::*;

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
        self.note(match &wish.home {
            Home::OfFolder => format!("import {}", wish.session.handle),
            home => format!("import {} into {home:?}", wish.session.handle),
        });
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

    fn ask_to_import(&mut self) {
        self.driver.click(&list::IMPORT_SESSION);
    }

    /// The daemon tells of one provider.
    fn list_providers(&mut self) {
        let screens = self.screens.clone();
        let entry = json!({ "provider": "mock", "status": "ready", "label": "Mock" });
        let catalog = vec![from(entry)].into();
        let host = self.host.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_session_providers(&host, None, &catalog, window, cx);
            });
        });
        self.settle();
        assert_eq!(self.asked.take(), ["sessions of mock"]);
    }
}

fn without_workspaces() -> Shown {
    Shown {
        workspaces: Workspaces::default(),
        ..directory(vec![])
    }
}

/// Neither has a workspace. The second one talks from now on.
fn with_two_hosts() -> App {
    let mut app = App::open(WIDE);
    app.tell(vec![]);
    app.show_directory(without_workspaces());
    app.add_second();
    app.host = HostId(SECOND.into());
    app.show_directory(without_workspaces());
    app
}

/// Opens the sheet over an empty list, with one session in it.
fn with_sessions() -> App {
    let mut app = App::open(WIDE);
    app.tell(vec![]);
    app.show_directory(without_workspaces());
    app.asked.take();
    app.driver.click(&list::IMPORT_SESSION);
    app.settle();
    assert_eq!(app.asked.take(), ["providers Some(None)"]);
    app.list_providers();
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

/// Also if there is a workspace for its folder already.
#[test]
fn the_page_for_a_new_workspace_imports_into_a_new_one() {
    for size in [WIDE, PHONE] {
        let mut app = open_page(size);
        let told = Told {
            sessions: importing::Abilities {
                lists: true,
                searches: true,
                fills_workspaces: true,
            },
            ..told()
        };
        app.follow(told);
        app.asked.take();
        app.driver.click(&names::NEW_WORKSPACE_IMPORT);
        app.settle();
        assert_eq!(app.asked.take(), ["providers Some(None)"]);
        app.list_providers();
        app.driver.click(&session());
        app.settle();
        // The daemon has told of its workspace already.
        let asked = app.asked.take();
        let wanted = ["import s into New", "providers None", "add /", "view d"];
        assert_eq!(asked[..4], wanted);
        assert!(!app.is_there(&names::NEW_WORKSPACE));
        assert!(!app.is_there(&names::NEW_WORKSPACE_IMPORT));
    }
}

/// Measured in the original.
#[test]
fn the_button_for_importing_has_its_place() {
    let mut app = open_page(size(px(1000.), px(800.)));
    let own = app.driver.find(&composer::BOX).unwrap();
    let button = app.driver.find(&names::NEW_WORKSPACE_IMPORT).unwrap();
    assert_eq!(button.origin - own.bottom_left(), point(px(0.), px(16.)));
    assert_eq!(button.size.height, px(32.));

    let mut app = open_page(PHONE);
    let button = app.driver.find(&names::NEW_WORKSPACE_IMPORT).unwrap();
    assert_eq!((button.top(), button.right()), (px(14.), px(378.)));
    assert_eq!(button.size.height, px(44.));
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

/// With one host there is nothing to choose, which the other tests show.
#[test]
fn with_two_hosts_the_user_says_which_one_to_import_from() {
    let mut app = with_two_hosts();
    app.ask_to_import();
    assert!(app.is_there(&list::HOST_PANEL));
    assert!(!app.is_there(&list::IMPORTING));
    app.driver.press("escape");
    assert!(!app.is_there(&list::HOST_PANEL));
    assert!(!app.is_there(&list::IMPORTING));

    // Typing leaves those that fit, and Enter takes the first of them.
    app.ask_to_import();
    app.driver.type_text("nowhere");
    assert!(!app.is_there(&list::host_row(SECOND)));
    app.driver.press("enter");
    assert!(app.is_there(&list::HOST_PANEL));
    app.driver.click(&list::HOST_SEARCH_CLEAR);
    app.driver.type_text(&SECOND.to_uppercase());
    assert!(!app.is_there(&list::host_row("host")));
    app.asked.take();
    app.driver.press("enter");
    app.settle();
    assert!(!app.is_there(&list::HOST_PANEL));
    assert_eq!(app.asked.take(), ["providers Some(None)"]);
    app.list_providers();
    assert!(app.is_there(&session()));

    // The other one has a list of its own.
    app.driver.press("escape");
    app.settle();
    app.ask_to_import();
    app.driver.click(&list::host_row("host"));
    app.settle();
    assert!(app.is_there(&list::IMPORTING));
    assert!(!app.is_there(&session()));
}

/// Its sizes are those of the original's styles.
#[test]
fn the_arrows_go_around_in_the_list_of_hosts() {
    let mut app = with_two_hosts();
    app.ask_to_import();
    app.settle();
    let panel = app.driver.find(&list::HOST_PANEL).unwrap();
    assert_eq!((panel.top(), panel.size.width), (px(48.), px(640.)));
    let row = app.driver.find(&list::host_row(SECOND)).unwrap();
    assert_eq!(
        (row.left(), row.size.height),
        (panel.left() + px(1.), px(56.))
    );
    let active = |app: &mut App| {
        let is_active = |host: &&str| {
            let heard = app.driver.heard(&list::host_row(host)).unwrap();
            heard.is_selected
        };
        let active: Vec<_> = ["host", SECOND].into_iter().filter(is_active).collect();
        active
    };
    let first = active(&mut app);
    assert_eq!(first.len(), 1);
    app.driver.press("up");
    let last = active(&mut app);
    assert_ne!(first, last);
    app.driver.press("down");
    assert_eq!(active(&mut app), first);
}

/// Its place was measured in the original.
#[test]
fn a_new_agent_offers_to_import_into_its_workspace() {
    for (size, gap) in [(WIDE, px(10.)), (PHONE, px(8.))] {
        let mut app = App::with_provider();
        app.driver.press(NEW_AGENT);
        app.driver.resize(size);
        app.asked.take();
        let own = app.driver.find(&composer::BOX).unwrap();
        let button = app.driver.find(&names::NEW_AGENT_IMPORT).unwrap();
        assert_eq!(own.origin - button.bottom_left(), point(px(0.), gap));
        assert_eq!(button.size.height, px(32.));
        app.driver.click(&names::NEW_AGENT_IMPORT);
        app.settle();
        assert_eq!(app.asked.take(), [r#"providers Some(Some("/"))"#]);
        assert!(app.is_there(&list::IMPORTING));
    }
}

#[test]
fn a_new_agent_that_starts_or_has_a_large_box_offers_no_import() {
    let mut app = App::with_provider();
    app.driver.press(NEW_AGENT);
    app.driver.click(&composer::MODEL);
    app.driver.click(&composer::model("mock", "large"));
    app.driver.wait(Duration::from_millis(16));
    app.driver.resize(PHONE);
    write_lines(&mut app);
    app.driver.click(&composer::ENLARGE);
    assert!(!app.is_there(&names::NEW_AGENT_IMPORT));
    app.driver.press("escape");
    assert!(app.is_there(&names::NEW_AGENT_IMPORT));
    app.driver.resize(WIDE);
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Go");
    app.driver.press("enter");
    app.settle();
    assert!(!app.is_there(&names::NEW_AGENT_IMPORT));
}
