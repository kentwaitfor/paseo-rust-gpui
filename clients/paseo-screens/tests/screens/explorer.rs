//! What stands beside a workspace: its files, its changes and what Git can do.

use paseo_changes::Diff;
use paseo_changes_view::names as changes;
use paseo_client::checkouts::{Action, CheckoutStatus, Fetched};
use paseo_client::files::Folder;
use paseo_client::files::folders::{self, Listed, NotChanged};
use paseo_files_view::names as file;
use paseo_protocol::CheckoutStatusResponsePayload;
use paseo_screens::{Checkout, FromCheckout, Look, Tree};
use paseo_ui::tree::pressed;
use paseo_workspaces::ExplorerView;

use super::files::{file_tab, with_files};
use super::*;

/// The checkouts that are followed, by their folders.
#[derive(Default)]
pub struct Folders(Heard<FromCheckout>);

impl Folders {
    pub fn folders(
        &self,
        workspace: &str,
        notes: Rc<RefCell<Vec<String>>>,
        hear: Hear<folders::Folders>,
    ) -> Rc<dyn Tree> {
        notes.borrow_mut().push(format!("tree of {workspace}"));
        Rc::new(Listing {
            notes,
            known: Rc::default(),
            hear: Rc::new(RefCell::new(hear)),
        })
    }

    pub fn checkout(
        &self,
        folder: &str,
        notes: Rc<RefCell<Vec<String>>>,
        refuses: Option<String>,
        hear: Hear<FromCheckout>,
        cx: &mut gpui::App,
    ) -> Rc<dyn Checkout> {
        Rc::new(Followed {
            notes,
            refuses,
            looks: Cell::default(),
            _listening: listen(&self.0, folder.to_owned(), hear, cx),
        })
    }
}

/// Every folder has a folder "src" and a file "a.rs" in it.
struct Listing {
    notes: Rc<RefCell<Vec<String>>>,
    known: Rc<RefCell<folders::Folders>>,
    hear: Rc<RefCell<Hear<folders::Folders>>>,
}

impl Tree for Listing {
    fn list(&self, folder: &str, cx: &mut gpui::App) -> Task<Listed> {
        self.notes.borrow_mut().push(format!("list {folder}"));
        let entry = |name: &str, kind: &str| {
            let path = match folder {
                "." => name.to_owned(),
                _ => format!("{folder}/{name}"),
            };
            from(json!({
                "name": name, "path": path, "kind": kind, "size": 1, "modifiedAt": TIME,
            }))
        };
        let folder = Folder {
            path: folder.to_owned(),
            entries: vec![entry("src", "directory"), entry("a.rs", "file")],
        };
        let (known, hear) = (self.known.clone(), self.hear.clone());
        cx.spawn(async move |cx| {
            let round = known.borrow_mut().asked(&folder.path);
            let listed = known.borrow_mut().answered(round, Ok(folder));
            let told = known.borrow().clone();
            cx.update(|cx| hear.borrow_mut()(told, cx));
            listed
        })
    }

    fn forget_all_but(&self, _: Vec<String>) {}

    fn change(
        &self,
        change: folders::Change,
        _: &mut gpui::App,
    ) -> Task<Result<String, NotChanged>> {
        self.notes.borrow_mut().push(format!("{change:?}"));
        Task::ready(Err(NotChanged::Refused(None)))
    }

    fn search(&self, text: &str, _: u32, _: &mut gpui::App) -> Task<Result<Vec<Found>, String>> {
        self.notes.borrow_mut().push(format!("search {text}"));
        Task::ready(Ok(vec![]))
    }
}

struct Followed {
    notes: Rc<RefCell<Vec<String>>>,
    refuses: Option<String>,
    looks: Cell<Option<Look>>,
    _listening: Task<()>,
}

impl Checkout for Followed {
    fn look(&self, at: Option<Look>, _: &mut gpui::App) {
        // It is told again and again.
        if self.looks.replace(at) == at {
            return;
        }
        let what = at.map_or("nothing".into(), |at| format!("{:?}", at.comparison));
        self.notes.borrow_mut().push(format!("changes {what}"));
    }

    fn run(&self, action: Action, _: &mut gpui::App) -> Task<Result<(), String>> {
        self.notes.borrow_mut().push(format!("{action:?}"));
        Task::ready(self.refuses.clone().map_or(Ok(()), Err))
    }

    fn branches(&self, _: &mut gpui::App) -> Task<Result<Vec<String>, String>> {
        Task::ready(Ok(vec!["main".into(), "other".into()]))
    }

    fn switch(&self, branch: &str, _: &mut gpui::App) -> Task<Result<(), String>> {
        self.notes.borrow_mut().push(format!("switch {branch}"));
        Task::ready(Ok(()))
    }

    fn bases(&self, _: &str, _: &mut gpui::App) -> Task<Result<Vec<String>, String>> {
        Task::ready(Ok(vec![]))
    }

    fn set_base(
        &self,
        workspace_id: &str,
        base: &str,
        _: &mut gpui::App,
    ) -> Task<Result<(), String>> {
        let told = format!("base of {workspace_id} {base}");
        self.notes.borrow_mut().push(told);
        Task::ready(Ok(()))
    }
}

impl App {
    /// The folder of the workspaces is a repository.
    fn show_checkout(&mut self, news: FromCheckout) {
        self.show_checkout_in("/repo", news);
    }

    fn show_checkout_in(&mut self, folder: &'static str, news: FromCheckout) {
        let checkouts = self.asked.explorer.0.clone();
        self.driver
            .update(|_, cx| cx.defer(move |cx| tell(&checkouts, folder, news, cx)));
    }

    /// What was asked about files, changes and Git.
    fn of_explorer(&self) -> Vec<String> {
        let mut told = self.asked.take();
        let others = ["view", "keep", "open", "look", "leave", "read"];
        told.retain(|told| !others.iter().any(|other| told.starts_with(other)));
        told
    }
}

fn in_git() -> FromCheckout {
    let said: CheckoutStatusResponsePayload = from(json!({
        "cwd": "/repo", "requestId": "r", "error": null, "isGit": true, "hasRemote": false,
        "isPaseoOwnedWorktree": false, "repoRoot": "/repo", "currentBranch": "feature",
        "isDirty": true, "baseRef": "main", "aheadBehind": { "ahead": 1, "behind": 0 },
        "aheadOfOrigin": null, "behindOfOrigin": null, "remoteUrl": null,
    }));
    FromCheckout::Status(Fetched {
        value: Some(Arc::new(CheckoutStatus::from(&said))),
        ..Fetched::default()
    })
}

fn changed_files() -> FromCheckout {
    let file = |path: &str| {
        Arc::new(paseo_content::diff::File {
            path: path.into(),
            old_path: None,
            change: paseo_content::diff::Change::Modified,
            additions: 1,
            deletions: 0,
            body: paseo_content::diff::Body::Hunks(vec![]),
        })
    };
    FromCheckout::Changes(Diff::Files {
        files: vec![file("a.rs")],
        is_too_large: false,
    })
}

/// Workspace "one" with its explorer.
fn beside(size: Size<Pixels>) -> App {
    let mut app = App::open(size);
    app.tell_files(agents(), true);
    if size == PHONE {
        app.driver.click(&shell::MENU_BUTTON);
        app.driver.wait(Duration::from_secs(1));
    }
    app.driver.click(&row("one"));
    app.driver.wait(Duration::from_secs(1));
    app
}

/// The button tells what a press on it would do.
fn is_beside(app: &mut App) -> bool {
    app.label(&shell::EXPLORER_TOGGLE).as_deref() == Some("Close Explorer sidebar")
}

fn explorer_tab(view: ExplorerView) -> Name {
    list::explorer_tab(view)
}

#[test]
fn the_explorer_lists_files_and_opens_them_in_one_tab() {
    let mut app = beside(WIDE);
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.driver.click(&explorer_tab(ExplorerView::Files));
    let told = app.of_explorer();
    assert!(told.contains(&"tree of /repo".to_owned()), "{told:?}");
    assert!(told.contains(&"list .".to_owned()), "{told:?}");
    app.driver.wait(Duration::from_millis(500));
    // The folder "src" comes first.
    app.driver.click(&pressed(&file::row(1)));
    assert!(app.is_there(&file_tab("a.rs")));
    app.driver.click(&pressed(&file::row(0)));
    app.driver.wait(Duration::from_millis(500));
    assert_eq!(app.of_explorer(), ["list src"]);
    // "src", "src/src", "src/a.rs" and "a.rs".
    app.driver.click(&pressed(&file::row(2)));
    assert!(app.is_there(&file_tab("src/a.rs")));
    assert!(!app.is_there(&file_tab("a.rs")), "it made room");
}

#[test]
fn a_tab_leads_to_its_file_in_the_explorer() {
    let mut app = with_files(&[json!({ "path": "src/a.rs" })]);
    let own = Subject::File("src/a.rs".into());
    app.driver.right_click(&list::tab(&own));
    app.driver
        .click(&list::tab_menu_item(&own, "reveal-in-files"));
    app.driver.wait(Duration::from_secs(1));
    let told = app.of_explorer();
    assert!(told.contains(&"list src".to_owned()), "{told:?}");
    assert!(app.is_there(&pressed(&file::row(3))));
}

#[test]
fn a_file_covers_the_explorer_again_on_a_phone() {
    let mut app = beside(PHONE);
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.driver.wait(Duration::from_secs(1));
    app.driver.click(&explorer_tab(ExplorerView::Files));
    app.driver.wait(Duration::from_millis(500));
    app.driver.click(&pressed(&file::row(1)));
    app.driver.wait(Duration::from_secs(1));
    assert!(!is_beside(&mut app));
    let files = app.asked.files.heard.borrow();
    assert!(files.contains_key("a.rs"));
}

#[test]
fn the_header_runs_git_and_tells_how_it_went() {
    let mut app = beside(WIDE);
    assert!(!app.is_there(&changes::GIT_FIRST));
    app.show_checkout(in_git());
    assert_eq!(app.label(&changes::GIT_FIRST).as_deref(), Some("Commit"));
    app.of_explorer();
    app.driver.click(&changes::GIT_FIRST);
    assert_eq!(app.of_explorer(), ["Commit"]);
    assert_eq!(app.label(&TOAST).as_deref(), Some("Committed"));
}

#[test]
fn a_failure_of_git_is_told_in_its_own_words() {
    let mut app = App::open(WIDE);
    app.asked.refuses.replace(Some("nothing to commit".into()));
    app.tell_files(agents(), true);
    app.driver.click(&row("one"));
    app.show_checkout(in_git());
    app.driver.click(&changes::GIT_FIRST);
    assert_eq!(app.label(&TOAST).as_deref(), Some("nothing to commit"));
}

#[test]
fn changes_are_followed_while_somebody_sees_them() {
    let mut app = beside(WIDE);
    app.show_checkout(in_git());
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.driver.click(&explorer_tab(ExplorerView::Changes));
    assert_eq!(app.of_explorer().last().unwrap(), "changes All");
    app.show_checkout(changed_files());
    assert!(app.is_there(&pressed(&changes::file(0))));

    app.driver.click(&changes::MODE);
    app.driver.click(&changes::MODE_UNCOMMITTED);
    assert_eq!(app.of_explorer(), ["changes Uncommitted"]);

    // Now they can be taken back, after a question.
    app.driver.right_click(&pressed(&changes::file(0)));
    let discard = Name::of(changes::file(0).as_str(), "revert");
    app.driver.click(&discard);
    app.driver.click(&YES);
    assert_eq!(app.of_explorer(), [r#"Discard(["a.rs"])"#]);

    app.driver.click(&shell::EXPLORER_TOGGLE);
    assert_eq!(app.of_explorer(), ["changes nothing"]);
}

#[test]
fn the_explorer_is_as_it_was_left() {
    let kept = Rc::new(Memory::default());
    let mut app = App::open_again(WIDE, &kept);
    app.tell_files(agents(), true);
    app.driver.click(&row("one"));
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.driver.click(&explorer_tab(ExplorerView::Files));
    app.driver.wait(Duration::from_secs(1));
    app.driver.click(&row("two"));
    assert!(!is_beside(&mut app), "each has its own");
    app.driver.click(&row("one"));
    assert!(is_beside(&mut app));
    drop(app);

    let mut app = App::open_again(WIDE, &kept);
    app.tell_files(agents(), true);
    app.driver.wait(Duration::from_secs(1));
    assert!(is_beside(&mut app));
    assert!(app.is_there(&pressed(&file::row(0))));
}

#[test]
fn the_menu_of_git_archives_the_workspace() {
    let mut app = App::open_to_archive(&[]);
    app.show_checkout_in("/", in_git());
    app.driver.click(&changes::GIT_ARROW);
    app.driver
        .click(&changes::git_item(paseo_git_actions::Action::Archive));
    app.driver.wait(Duration::from_millis(500));
    assert_eq!(app.archived(), ["inspect one", "archive one"]);
}
