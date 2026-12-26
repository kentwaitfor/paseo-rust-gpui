//! Workspaces and files that open in other programs of this device.

use std::cell::RefCell;

use paseo_changes_view::names as changes;
use paseo_client::checkouts::CheckoutStatus;
use paseo_editors::{Icon, Kind, Offer, Request};
use paseo_editors_view::names as button;
use paseo_files_view::names as file;
use paseo_screens::{FromCheckout, Programs};
use paseo_ui::toast::TOAST;
use paseo_ui::tree::pressed;

use super::explorer::in_git;
use super::files::{file_tab, with_files};
use super::*;

/// An editor, Finder, and a program that only opens some workspaces.
#[derive(Default)]
struct Installed {
    notes: RefCell<Vec<String>>,
    refuses: RefCell<Option<String>>,
}

impl Installed {
    fn answer(&self, note: String) -> Task<Result<(), String>> {
        self.notes.borrow_mut().push(note);
        Task::ready(self.refuses.borrow().clone().map_or(Ok(()), Err))
    }

    fn take(&self) -> Vec<String> {
        self.notes.take()
    }
}

impl Programs for Installed {
    fn offered(&self, workspace: Option<String>, _: &gpui::App) -> Task<Option<Vec<Offer>>> {
        let offer = |id, label, kind| Offer {
            id,
            label,
            kind,
            icon: Icon::Folder,
        };
        let mut offers = vec![
            offer("zed", "Zed", Kind::Editor),
            offer("code", "VS Code", Kind::Editor),
            offer("finder", "Finder", Kind::FileManager),
        ];
        if workspace.is_some() {
            offers.push(offer("xcode", "Xcode", Kind::Editor));
        }
        self.notes
            .borrow_mut()
            .push(format!("look for {workspace:?}"));
        Task::ready(Some(offers))
    }

    fn open(&self, program: &str, request: Request, _: &gpui::App) -> Task<Result<(), String>> {
        let (file, line) = (request.file.unwrap_or_default(), request.line);
        let line = line.map(|line| format!(":{line}")).unwrap_or_default();
        self.answer(format!("{program} {} {file}{line}", request.workspace))
    }

    fn open_by_default(&self, path: String, _: &gpui::App) -> Task<Result<(), String>> {
        self.answer(format!("open {path}"))
    }
}

/// Workspace "one" is open with this file in front. The daemon is on this device if it `is_near`.
fn with_programs(path: Value, is_near: bool) -> (App, Rc<Installed>) {
    let mut app = with_files(&[path]);
    let programs = Rc::new(Installed::default());
    let (screens, own) = (app.screens.clone(), programs.clone());
    app.driver.update(|_, cx| {
        screens.update(cx, |screens, cx| screens.use_programs(own, cx));
    });
    let agents = vec![agent("a", "one", &json!({}))];
    let mut told = App::told(agents.clone(), true);
    told.directory = directory_in("/repo", agents, &["one", "two"]);
    told.workspaces.opens_folders = is_near;
    app.follow(told);
    (app, programs)
}

fn item(path: &str, item: &str) -> Name {
    list::tab_menu_item(&Subject::File(path.into()), item)
}

#[test]
fn the_button_opens_the_workspace_or_the_file_in_front() {
    let kept = json!({ "path": "src/a.rs", "lineStart": 7 });
    let (mut app, programs) = with_programs(kept, true);
    let mut looked = programs.take();
    looked.sort();
    assert_eq!(looked, [r#"look for None"#, r#"look for Some("/repo")"#]);
    let label = app.label(&button::FIRST);
    assert_eq!(label.as_deref(), Some("Open a.rs in Zed"));
    app.driver.click(&button::FIRST);
    assert_eq!(programs.take(), ["zed /repo /repo/src/a.rs:7"]);

    // The chat is in front now.
    app.driver.click(&agent_tab("a"));
    let label = app.label(&button::FIRST);
    assert_eq!(label.as_deref(), Some("Open workspace in Zed"));
    app.driver.click(&button::FIRST);
    assert_eq!(programs.take(), ["zed /repo "]);

    programs
        .refuses
        .replace(Some("Editor target unavailable: Zed".into()));
    app.driver.click(&button::FIRST);
    let said = app.label(&TOAST);
    assert_eq!(said.as_deref(), Some("Editor target unavailable: Zed"));
}

#[test]
fn another_program_is_kept_for_the_project() {
    let (mut app, programs) = with_programs(json!({ "path": "a.rs" }), true);
    programs.take();
    app.driver.click(&button::ARROW);
    app.driver.click(&button::item("xcode"));
    assert_eq!(programs.take(), [""; 0], "a choice opens nothing");
    app.driver.click(&button::FIRST);
    assert_eq!(programs.take(), ["xcode /repo /repo/a.rs"]);
    let kept = app.driver.update(|_, cx| {
        let project = paseo_editors::Preference::new("host", "repo");
        paseo_ui::storage::storage(cx).read(project.key())
    });
    assert_eq!(kept.as_deref(), Some("xcode"));
}

#[test]
fn the_button_leads_to_the_page_of_a_branch() {
    let (mut app, _) = with_programs(json!({ "path": "/etc/b" }), false);
    assert!(!app.is_there(&button::FIRST));
    let FromCheckout::Status(mut told) = in_git() else {
        unreachable!()
    };
    let mut status: CheckoutStatus = told.value.as_deref().expect("it is told").clone();
    let git = status.git.as_mut().expect("it has Git");
    git.remote_url = Some("git@github.com:some/where.git".into());
    told.value = Some(Arc::new(status));
    app.show_checkout(FromCheckout::Status(told));
    app.driver.click(&agent_tab("a"));
    let label = app.label(&button::FIRST);
    assert_eq!(label.as_deref(), Some("Open workspace in GitHub"));
    assert!(!app.is_there(&button::ARROW), "there is nothing to choose");
    assert!(app.is_there(&changes::GIT_FIRST));
}

#[test]
fn the_menu_of_a_tab_leads_to_other_programs() {
    let (mut app, programs) = with_programs(json!({ "path": "src/a.rs" }), true);
    programs.take();
    let mut choose = |name: &str| {
        app.driver.right_click(&file_tab("src/a.rs"));
        let label = app.label(&item("src/a.rs", name));
        app.driver.click(&item("src/a.rs", name));
        label
    };
    let label = choose("reveal-in-file-manager");
    assert_eq!(label.as_deref(), Some("Reveal in Finder"));
    assert_eq!(programs.take(), ["finder /repo /repo/src/a.rs"]);
    let label = choose("open-in-default-app");
    assert_eq!(label.as_deref(), Some("Open in default app"));
    assert_eq!(programs.take(), ["open /repo/src/a.rs"]);
    app.asked.take();
    app.driver.right_click(&file_tab("src/a.rs"));
    app.driver.click(&item("src/a.rs", "download"));
    let told = app.asked.take();
    assert!(told.contains(&"download src/a.rs in /repo".to_owned()));
}

#[test]
fn nothing_else_opens_what_another_device_has() {
    let (mut app, programs) = with_programs(json!({ "path": "a.rs" }), false);
    app.driver.right_click(&file_tab("a.rs"));
    assert!(app.is_there(&item("a.rs", "download")));
    assert!(!app.is_there(&item("a.rs", "reveal-in-file-manager")));
    assert!(!app.is_there(&item("a.rs", "open-in-default-app")));
    assert_eq!(programs.take(), [""; 0]);
}

#[test]
fn the_explorer_leads_to_other_programs() {
    let (mut app, programs) = with_programs(json!({ "path": "src/a.rs" }), true);
    app.driver.right_click(&file_tab("src/a.rs"));
    app.driver.click(&item("src/a.rs", "reveal-in-files"));
    app.driver.wait(Duration::from_secs(1));
    programs.take();
    let mut choose = |row: usize, name: &str| {
        app.driver.right_click(&pressed(&file::row(row)));
        let item = Name::of(file::row(row).as_str(), name);
        let label = app.label(&item);
        if label.is_some() {
            app.driver.click(&item);
        } else {
            app.driver.press("escape");
        }
        label
    };
    let label = choose(0, "open-in-editor");
    assert_eq!(label.as_deref(), Some("Open in Zed"));
    assert_eq!(programs.take(), ["zed /repo/src "]);
    let label = choose(0, "reveal");
    assert_eq!(label.as_deref(), Some("Reveal in Finder"));
    assert_eq!(programs.take(), ["finder /repo /repo/src"]);
    assert_eq!(choose(3, "open-in-editor"), None);
}
