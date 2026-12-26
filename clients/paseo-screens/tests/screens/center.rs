//! The command center: how it opens, what it lists, and what comes of what is chosen.

use std::pin::Pin;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App as Gpui, Task};
use paseo_archive::{ArchivedAgent, Before, Latest, LatestWorkspace, Place, Workspace};
use paseo_client::questions::Failure;
use paseo_command_center::Tab;
use paseo_command_center_contents::{Answer as Found, Ask, Can};
use paseo_command_center_view::names as center;
use paseo_screens::{Answer, Hear, LatestAgents, LatestWorkspaces, SearchesArchive, Told};
use paseo_ui::driver::Driver;
use paseo_ui::names::{self as shell, Name};
use paseo_ui::shell::Shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::toast::TOAST;
use paseo_workspaces::HostId;
use paseo_workspaces_view::names as list;
use paseo_workspaces_view::new_workspace::names as fields;
use serde_json::json;

use crate::changing::key;
use crate::settings::open_settings;
use crate::{App, Asked, PHONE, TIME, WIDE, agents, directory, from, row, with_terminals};

impl SearchesArchive for Asked {
    fn find(&self, ask: Ask) -> Pin<Box<dyn Future<Output = Found>>> {
        let found = match ask {
            Ask::Workspaces(host, asked, ticket) => {
                self.note(format!("archive {}", asked.query.unwrap_or_default()));
                let answer = from(json!({
                    "type": "workspace.archive.list.response",
                    "payload": {
                        "requestId": "", "hasMore": false, "workspaces": [{
                            "workspaceId": "old", "projectId": "repo", "projectName": "repo",
                            "name": "old", "branch": null, "archivedAt": TIME, "agents": [],
                        }],
                    },
                }));
                Found::Workspaces(host, ticket, Ok(answer))
            }
            Ask::Agents(place, _, ticket) => Found::Agents(place, ticket, Err(Failure::Closed)),
            Ask::History(host, _, ticket) => Found::History(host, ticket, Err(Failure::Closed)),
            Ask::Files(_, asked, ticket) => {
                self.note(format!("files {}", asked.query));
                let answer = from(json!({
                    "type": "directory_suggestions_response",
                    "payload": {
                        "requestId": "", "error": null, "directories": [],
                        "entries": [{ "path": "src/main.rs", "kind": "file" }],
                    },
                }));
                Found::Files(ticket, Ok(answer))
            }
        };
        Box::pin(async move { found })
    }

    fn follow_archive(&self, mut hear: Hear<LatestWorkspaces>, cx: &mut Gpui) -> Task<()> {
        self.note("follow the archive".into());
        cx.spawn(async move |cx| {
            let workspace = Workspace {
                place: Place {
                    host: HostId("host".into()),
                    workspace: "old".into(),
                },
                name: "old".into(),
                project: None,
                project_id: None,
                branch: None,
                archived_at: 0,
                agents: vec![],
            };
            let latest = Latest {
                rows: vec![LatestWorkspace {
                    workspace: Rc::new(workspace),
                    background: false,
                    before: Before {
                        archived_at: TIME.into(),
                        workspace: "old".into(),
                    },
                }],
                is_all: false,
            };
            cx.update(|cx| hear(Rc::new(latest), cx));
        })
    }

    fn follow_archived_agents(
        &self,
        place: Place<HostId>,
        mut hear: Hear<Result<LatestAgents, String>>,
        cx: &mut Gpui,
    ) -> Task<()> {
        self.note(format!("follow the archive of {}", place.workspace));
        let agent = ArchivedAgent {
            place,
            id: "gone".into(),
            title: Some("Long gone".into()),
            provider: "claude".into(),
            archived_at: 0,
        };
        let latest = Latest {
            rows: vec![Rc::new(agent)],
            is_all: true,
        };
        cx.spawn(async move |cx| cx.update(|cx| hear(Ok(Rc::new(latest)), cx)))
    }

    fn follow_plainness(&self, folder: &str, mut hear: Hear<bool>, cx: &mut Gpui) -> Task<()> {
        let is_plain = folder == "/plain";
        cx.spawn(async move |cx| cx.update(|cx| hear(is_plain, cx)))
    }

    fn restore_workspace(&self, workspace: &str) -> Answer<()> {
        self.note(format!("restore {workspace}"));
        self.answer(())
    }
}

/// With the key that most shortcuts have.
pub(super) fn with(driver: &mut Driver, key: &str) {
    let held = match Keyboard::NATIVE {
        Keyboard::Mac => "cmd",
        Keyboard::Other => "ctrl",
    };
    driver.press(&format!("{held}-{key}"));
}

pub(super) fn entry(id: &str) -> Name {
    Name::of("command-center-entry", id)
}

fn found(workspace: &str) -> Name {
    Name::of("command-center-workspace", key(workspace))
}

impl App {
    /// The daemon can search its archive.
    pub(super) fn with_archive() -> Self {
        let mut app = Self::open(WIDE);
        app.follow(Told {
            host: Some("host".into()),
            is_connected: true,
            archive: Can::of(|_| true),
            directory: directory(agents()),
            ..Told::default()
        });
        app.settle();
        let asked = app.asked.take();
        assert!(asked.contains(&"follow the archive".into()), "{asked:?}");
        app
    }

    pub(super) fn is_open(&mut self) -> bool {
        self.is_there(&center::PANEL)
    }
}

#[test]
fn its_key_opens_and_closes_it() {
    let mut app = App::open(WIDE);
    with(&mut app.driver, "k");
    assert!(!app.is_open(), "there is no daemon yet");
    app.tell(agents());
    with(&mut app.driver, "k");
    assert!(app.is_open());
    assert!(app.driver.has_focus(&center::INPUT));
    with(&mut app.driver, "k");
    assert!(!app.is_open());

    app.driver.click(&shell::SIDEBAR_SEARCH);
    assert!(app.is_open());
    app.driver.press("escape");
    assert!(!app.is_open());
}

#[test]
fn it_opens_with_all_that_is_known_and_marks_the_first_row() {
    let mut app = App::with_archive();
    app.driver.click(&row("one"));
    let asked = app.asked.take();
    assert!(
        asked.contains(&"follow the archive of one".into()),
        "{asked:?}"
    );
    with(&mut app.driver, "k");
    assert!(app.is_there(&found("two")));
    assert!(app.is_there(&found("old")));
    app.driver.press("enter");
    assert!(app.asked.take().contains(&"view c".into()));
}

#[test]
fn a_workspace_that_is_chosen_opens() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.asked.take();
    with(&mut app.driver, "k");
    app.driver.type_text("two");
    app.settle();
    assert!(app.is_there(&found("two")));
    app.driver.press("enter");
    assert!(!app.is_open());
    assert!(app.asked.take().contains(&"view c".into()));
}

#[test]
fn on_a_phone_a_workspace_that_is_chosen_covers_the_sidebar() {
    let mut app = App::open(PHONE);
    app.tell(agents());
    app.driver.click(&shell::MENU_BUTTON);
    app.settle();
    app.driver.click(&shell::SIDEBAR_SEARCH);
    app.settle();
    app.driver.type_text("two");
    app.settle();
    app.driver.click(&found("two"));
    app.settle();
    assert!(app.is_there(&list::HEADER_TITLE));
    let sidebar = app.driver.find(&row("two"));
    assert!(sidebar.is_none_or(|row| row.right() <= gpui::px(0.)));
}

#[test]
fn an_action_does_the_same_as_its_keys() {
    // The program in the terminal gets most keys.
    let mut app = with_terminals(&["t"]);
    app.driver.click(&shell::SIDEBAR_SEARCH);
    app.driver.type_text("new terminal");
    app.settle();
    app.driver.click(&entry("workspace:tab:new-terminal"));
    assert!(!app.is_open());
    assert_eq!(crate::wanted(&app), ["create in one"]);

    // What the app can't do yet is not listed.
    app.driver.click(&shell::SIDEBAR_SEARCH);
    app.driver.type_text("schedules");
    app.settle();
    assert!(!app.is_there(&entry("root:schedules")));
}

#[test]
fn the_switcher_stays_open_without_a_key() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.asked.take();
    with(&mut app.driver, "k");
    app.driver.type_text("recent");
    app.settle();
    app.driver.press("enter");
    app.settle();
    assert!(app.is_there(&list::recent_row(&key("two"))));
    app.driver.press("enter");
    assert!(app.asked.take().contains(&"view c".into()));
}

#[test]
fn it_searches_the_archive_and_brings_back_from_it() {
    let mut app = App::with_archive();
    with(&mut app.driver, "y");
    app.settle();
    assert!(app.is_there(&center::tab(Tab::Archived)));
    assert!(app.is_there(&found("old")));
    assert!(app.asked.take().is_empty(), "the host has told it before");
    app.driver.type_text("old");
    app.driver.wait(Duration::from_secs(1));
    assert_eq!(app.asked.take(), ["archive old"]);
    assert!(app.is_there(&found("old")));

    app.asked.is_broken.set(true);
    let unarchive = Name::of("command-center-unarchive", key("old"));
    app.driver.click(&unarchive);
    assert_eq!(app.asked.take(), ["restore old"]);
    app.settle();
    let toast = app.driver.heard(&TOAST).and_then(|toast| toast.label);
    assert!(toast.unwrap_or_default().contains("too long"));
    assert!(app.is_open());
}

#[test]
fn it_searches_the_files_of_the_open_workspace() {
    let mut app = App::with_archive();
    app.driver.click(&row("one"));
    app.asked.take();
    with(&mut app.driver, "p");
    app.settle();
    let asked = app.asked.take();
    assert!(asked.contains(&"files ".into()), "{asked:?}");
    assert!(app.is_there(&Name::of("command-center-file-row", "src/main.rs")));
}

#[test]
fn without_a_workspace_the_key_for_files_chooses_a_project() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    with(&mut app.driver, "p");
    app.settle();
    assert!(!app.is_open());
    assert!(app.is_there(&fields::ADD_PROJECT));
    app.driver.press("escape");

    // In the settings there is nothing to search.
    app.driver.click(&row("one"));
    open_settings(&mut app);
    with(&mut app.driver, "p");
    app.settle();
    assert!(!app.is_open());
}

#[test]
fn it_lists_the_pin_only_if_the_daemon_has_pins() {
    let mut app = App::with_archive();
    app.driver.click(&row("one"));
    app.asked.take();
    let pins = |app: &mut App| {
        with(&mut app.driver, "k");
        app.driver.type_text("pin to top");
        app.settle();
        let is_there = app.is_there(&entry("workspace:workspace:pin"));
        app.driver.press("escape");
        is_there
    };
    assert!(!pins(&mut app), "this daemon has no pins");
    app.follow(Told {
        host: Some("host".into()),
        is_connected: true,
        workspaces: paseo_workspaces::Abilities {
            pins: true,
            ..Default::default()
        },
        directory: directory(agents()),
        ..Told::default()
    });
    assert!(pins(&mut app));
}

/// The settings are in front of the workspace that was open.
#[test]
fn a_workspace_that_is_chosen_leaves_the_settings() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    open_settings(&mut app);
    app.asked.take();
    with(&mut app.driver, "k");
    assert!(app.is_open());
    assert!(app.driver.has_focus(&center::INPUT));
    app.driver.type_text("two");
    app.settle();
    assert!(app.is_there(&found("two")));
    app.driver.press("enter");
    app.settle();
    let asked = app.asked.take();
    let open = app.is_open();
    assert!(asked.contains(&"view c".into()), "{asked:?} {open}");
    let is_covered = app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("a shell");
        shell.read(cx).has_front()
    });
    assert!(!is_covered);
}
