//! The page for a new workspace.

use paseo_attachments_view::names as attached;
use paseo_client::checkouts::Git;
use paseo_client::checkouts::branches::BranchDetail;
use paseo_client::creation::NewWorkspace;
use paseo_protocol::{CheckoutWorktree, CreationSnapshotWorkspace};
use paseo_screens::{Machine, Workspaces as PageDaemon};
use paseo_workspaces_view::new_workspace::names as fields;

use super::forks::open_forkable;
use super::rewind::ROW;
use super::*;

/// What the page asks of the daemon.
#[derive(Default)]
pub(crate) struct AskedByPage {
    questions: RefCell<Vec<String>>,
    gits: Heard<Option<Git>>,
    order: Rc<RefCell<Order>>,
}

/// The workspace that the daemon has to make.
#[derive(Default)]
struct Order {
    new: Option<NewWorkspace>,
    ready: Option<Hear<CreationSnapshotWorkspace>>,
    result: Option<Result<Option<String>, Failure>>,
    waker: Option<Waker>,
}

impl PageDaemon for Asked {
    fn make_workspace(
        &self,
        new: NewWorkspace,
        ready: Hear<CreationSnapshotWorkspace>,
        cx: &mut gpui::App,
    ) -> Task<Result<Option<String>, Failure>> {
        let order = self.page.order.clone();
        order.replace(Order {
            new: Some(new),
            ready: Some(ready),
            ..Order::default()
        });
        cx.spawn(async move |_| {
            poll_fn(move |cx| {
                let mut order = order.borrow_mut();
                order.waker = Some(cx.waker().clone());
                order.result.take().map_or(Poll::Pending, Poll::Ready)
            })
            .await
        })
    }

    fn follow_git(&self, folder: &str, hear: Hear<Option<Git>>, cx: &mut gpui::App) -> Task<()> {
        listen(&self.page.gits, folder.into(), hear, cx)
    }

    fn list_branches(&self, folder: &str, text: &str) -> Answer<Vec<BranchDetail>> {
        self.page.ask(format!("branches of {folder} for {text:?}"));
        self.answer(from(json!([
            { "name": "main", "committerDate": 0, "hasLocal": true, "hasRemote": true },
            { "name": "other", "committerDate": 0, "hasLocal": true, "hasRemote": false },
        ])))
    }

    fn search_changes(&self, folder: &str, text: &str) -> Answer<Vec<Reference>> {
        self.page.ask(format!("changes of {folder} for {text:?}"));
        self.answer(vec![change()])
    }

    fn list_worktrees(&self, folder: &str) -> Answer<Vec<CheckoutWorktree>> {
        self.page.ask(format!("worktrees of {folder}"));
        self.answer(from(json!([{
            "path": "/trees/old", "branchName": "old", "head": "abc", "createdAt": TIME,
            "containsCwd": false,
        }])))
    }
}

impl AskedByPage {
    fn ask(&self, what: String) {
        self.questions.borrow_mut().push(what);
    }

    /// Whether somebody wanted a workspace since this was asked last.
    pub(crate) fn was_ordered(&self) -> bool {
        self.order.borrow_mut().new.take().is_some()
    }
}

fn change() -> Reference {
    from(json!({
        "kind": "change_request", "number": 8, "title": "Add it", "body": null,
        "url": "https://example.com/a/b/pull/8", "baseRefName": "main", "headRefName": "add-it",
    }))
}

pub(crate) fn told() -> Told {
    Told {
        host: Some("host".into()),
        machine: Machine {
            label: "Box".into(),
            ..Machine::default()
        },
        is_connected: true,
        has_times: true,
        adds_workspaces: true,
        adds_loose_workspaces: true,
        lists_worktrees: true,
        chooses_actions: true,
        projects: paseo_workspaces::adding::Abilities {
            adds: true,
            creates_folders: true,
            ..Default::default()
        },
        directory: directory(agents()),
        ..Told::default()
    }
}

/// The page, with a daemon that can do everything.
pub(crate) fn open_page(size: Size<Pixels>) -> App {
    let mut app = App::open(size);
    app.follow(told());
    app.provide();
    app.asked.take();
    app
}

impl App {
    fn questions(&self) -> Vec<String> {
        self.asked.page.questions.take()
    }

    /// The card beside a workspace goes when the mouse leaves its row. It can lie over the page.
    pub(crate) fn leave_the_list(&mut self) {
        self.driver.hover(&composer::TEXT);
        self.driver.wait(Duration::from_secs(1));
    }

    pub(crate) fn pick(&mut self, field: &Name, choice: &Name) {
        self.driver.click(field);
        self.driver.wait(Duration::from_millis(300));
        self.driver.click(choice);
        self.driver.wait(Duration::from_millis(300));
    }

    pub(crate) fn pick_first_model(&mut self) {
        self.driver.click(&composer::MODEL);
        self.driver.click(&composer::model("mock", "small"));
        self.driver.wait(Duration::from_millis(16));
    }

    /// What the daemon has to make a workspace from.
    pub(crate) fn source(&self) -> Value {
        let order = self.asked.page.order.borrow();
        json!(order.new.as_ref().expect("an order").source)
    }

    pub(crate) fn first_message(&self) -> Option<String> {
        let order = self.asked.page.order.borrow();
        let new = order.new.as_ref().expect("an order");
        new.agent.as_ref().map(|agent| agent.prompt.text.clone())
    }

    /// How many bytes each picture of the first message has.
    pub(crate) fn first_pictures(&self) -> Vec<usize> {
        let order = self.asked.page.order.borrow();
        let new = order.new.as_ref().expect("an order");
        let agent = new.agent.as_ref().expect("an agent");
        let pictures = agent.prompt.pictures.iter();
        pictures.map(|picture| picture.bytes.len()).collect()
    }

    /// The model of the first agent, and how much goes with its message.
    pub(crate) fn first_agent(&self) -> (Option<String>, usize) {
        let order = self.asked.page.order.borrow();
        let new = order.new.as_ref().expect("an order");
        let agent = new.agent.as_ref().expect("an agent");
        (agent.model.clone(), agent.prompt.attachments.len())
    }

    /// The daemon has made it, and may still start the agent.
    pub(crate) fn make(&mut self, id: &str) {
        let made = json!({
            "id": id, "projectId": "repo", "projectDisplayName": "repo", "projectRootPath": "/",
            "workspaceDirectory": format!("/trees/{id}"), "projectKind": "git", "workspaceKind": "local_checkout",
            "name": id, "status": "done", "statusEnteredAt": null, "activityAt": null,
            "diffStat": null, "archivingAt": null, "scripts": [], "createdAt": TIME,
        });
        let ready = self.asked.page.order.borrow_mut().ready.take();
        let mut ready = ready.expect("an order");
        // Nobody holds the window when a daemon tells something.
        self.driver
            .update(|_, cx| cx.defer(move |cx| ready(from(made), cx)));
    }

    pub(crate) fn finish_order(&mut self, result: Result<Option<String>, Failure>) {
        let mut order = self.asked.page.order.borrow_mut();
        order.result = Some(result);
        let waker = order.waker.take();
        drop(order);
        waker.expect("somebody waits").wake();
        self.driver.wait(Duration::from_millis(16));
    }
}

#[test]
fn who_has_no_workspace_open_can_make_one() {
    let mut app = App::open(WIDE);
    assert!(!app.is_there(&names::NEW_WORKSPACE), "nothing is known yet");
    app.follow(told());
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert!(app.is_there(&composer::CREATE));
    assert!(!app.is_there(&list::HEADER_TITLE));
    app.driver.click(&row("one"));
    assert!(!app.is_there(&names::NEW_WORKSPACE));
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert!(!app.is_there(&list::HEADER_TITLE));
    // The project is chosen already.
    assert!(app.is_there(&fields::PLACE));
}

/// Measured in the original.
#[test]
fn the_page_has_its_places() {
    let mut app = open_page(size(px(1000.), px(800.)));
    let title = app.driver.find(&names::NEW_WORKSPACE_TITLE).unwrap();
    let row = app.driver.find(&fields::FIELDS).unwrap();
    let own = app.driver.find(&composer::BOX).unwrap();
    assert_eq!(row.top() - title.bottom(), px(32.));
    assert_eq!(own.top() - row.top(), px(44.));
    assert_eq!((own.left(), own.size), (px(336.), size(px(648.), px(116.))));
    // Below the box there is room for a button.
    assert_eq!((title.top() + own.bottom() + px(48.)) / 2., px(388.));
    let button = app.driver.find(&composer::CREATE).unwrap();
    let place = button.origin - own.origin;
    assert_eq!(place, point(px(609.), px(75.)));
    assert_eq!(button.size, size(px(28.), px(28.)));

    let mut app = open_page(PHONE);
    assert!(!app.is_there(&names::NEW_WORKSPACE_TITLE));
    let own = app.driver.find(&composer::BOX).unwrap();
    assert_eq!(own.origin, point(px(16.), px(708.)));
    assert_eq!(own.size, size(px(358.), px(120.)));
    let row = app.driver.find(&fields::FIELDS).unwrap();
    assert_eq!(row.bottom(), px(692.));
    let button = app.driver.find(&composer::CREATE).unwrap();
    assert_eq!(button.origin, point(px(329.), px(783.)));
    assert_eq!(button.size, size(px(36.), px(36.)));
}

#[test]
fn a_workspace_can_begin_without_a_message() {
    let mut app = open_page(WIDE);
    app.driver.click(&composer::CREATE);
    assert_eq!(app.source()["kind"], "directory");
    assert_eq!(app.source()["path"], "/");
    assert_eq!(app.first_message(), None);
    assert!(app.is_there(&names::NEW_WORKSPACE));
    app.make("two");
    assert!(!app.is_there(&names::NEW_WORKSPACE));
    assert!(app.is_there(&list::HEADER_TITLE));
    app.finish_order(Ok(None));
    assert!(app.is_there(&list::HEADER_TITLE));
}

#[test]
fn the_first_agent_goes_into_the_new_workspace() {
    let mut app = open_page(WIDE);
    app.pick_first_model();
    app.driver.type_text("Go");
    app.driver.press("enter");
    assert_eq!(app.first_message().as_deref(), Some("Go"));
    // The text stays until the workspace is there.
    assert_eq!(app.written(), "Go");
    app.make("two");
    let draft = app.draft();
    assert!(app.is_there(&list::tab(&draft)));
    assert_eq!(app.written(), "");
    app.finish_order(Ok(Some("c".into())));
    assert!(!app.is_there(&list::tab(&draft)));
    assert!(app.is_there(&agent_tab("c")));

    // The next one begins with an empty box.
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    assert_eq!(app.written(), "");
}

#[test]
fn a_message_needs_a_model() {
    let mut app = open_page(WIDE);
    app.driver.type_text("Go");
    app.driver.press("enter");
    assert!(app.asked.page.order.borrow().new.is_none());
    assert_eq!(app.written(), "Go");
}

#[test]
fn a_workspace_that_fails_can_be_tried_again() {
    let mut app = open_page(WIDE);
    app.pick_first_model();
    app.driver.type_text("Go");
    app.driver.press("enter");
    app.finish_order(Err(Failure::TimedOut("It took too long".into())));
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert_eq!(app.written(), "Go");
    app.asked.page.order.take();
    app.driver.click(&composer::CREATE);
    assert_eq!(app.first_message().as_deref(), Some("Go"));
}

#[test]
fn who_leaves_the_page_stays_where_they_are() {
    let mut app = open_page(WIDE);
    app.pick_first_model();
    app.driver.type_text("Go");
    app.driver.press("enter");
    app.driver.click(&row("one"));
    app.make("two");
    assert!(app.is_there(&agent_tab("a")));
    app.finish_order(Ok(Some("new".into())));
    assert!(app.is_there(&agent_tab("a")));
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    assert_eq!(app.written(), "", "it was sent");
}

#[test]
fn a_failure_is_told_to_who_has_left() {
    let mut app = open_page(WIDE);
    app.pick_first_model();
    app.driver.type_text("Go");
    app.driver.press("enter");
    app.driver.click(&row("one"));
    app.finish_order(Err(Failure::TimedOut("It took too long".into())));
    assert!(app.said().contains("It took too long"));
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    assert_eq!(app.written(), "Go");
}

#[test]
fn a_new_worktree_starts_from_the_default_branch() {
    let mut app = open_page(WIDE);
    assert_eq!(app.questions(), ["worktrees of /"]);
    assert!(!app.is_there(&fields::BASE));
    app.pick(&fields::PLACE, &fields::NEW_WORKTREE);
    assert!(app.is_there(&fields::BASE));
    assert_eq!(app.questions(), [r#"branches of / for """#]);
    let git = Git {
        branch: Some("mine".into()),
        default_base: Some(Some("refs/heads/main".into())),
        ..Git::default()
    };
    let gits = app.asked.page.gits.clone();
    app.driver
        .update(|_, cx| cx.defer(move |cx| tell(&gits, "/", Some(git), cx)));
    app.driver.click(&composer::CREATE);
    let source = app.source();
    assert_eq!(source["kind"], "worktree");
    assert_eq!(source["cwd"], "/");
    assert!(source.to_string().contains("refs/heads/main"), "{source}");
}

#[test]
fn an_existing_worktree_is_opened_as_it_is() {
    let mut app = open_page(WIDE);
    app.pick(&fields::PLACE, &fields::EXISTING_WORKTREE);
    app.driver.click(&composer::CREATE);
    assert_eq!(app.source()["kind"], "directory");
    assert_eq!(app.source()["path"], "/trees/old");
}

#[test]
fn the_change_that_it_starts_from_goes_with_the_message() {
    let mut app = open_page(WIDE);
    app.pick(&fields::PLACE, &fields::NEW_WORKTREE);
    app.questions();
    app.driver.click(&fields::BASE);
    app.driver.wait(Duration::from_millis(300));
    assert!(app.questions().contains(&r#"changes of / for """#.into()));
    app.driver.click(&fields::CHANGES);
    app.driver.click(&fields::change(8));
    app.driver.wait(Duration::from_millis(300));
    app.pick_first_model();
    app.driver.type_text("Go");
    app.driver.press("enter");
    let source = app.source();
    assert_eq!(source["kind"], "worktree");
    let order = app.asked.page.order.borrow();
    let agent = order.new.as_ref().unwrap().agent.as_ref().unwrap();
    assert_eq!(agent.prompt.attachments.len(), 1);
}

#[test]
fn a_workspace_needs_no_project() {
    let mut app = open_page(WIDE);
    app.pick(&fields::PROJECT, &fields::NO_PROJECT);
    assert!(!app.is_there(&fields::PLACE));
    app.driver.click(&composer::CREATE);
    assert_eq!(app.source()["kind"], "managed_directory");
}

#[test]
fn the_place_is_the_one_of_the_last_time() {
    let kept = Rc::new(Memory::default());
    let mut app = App::open_again(WIDE, &kept);
    app.follow(told());
    app.pick(&fields::PLACE, &fields::NEW_WORKTREE);
    let mut again = App::open_again(WIDE, &kept);
    again.follow(told());
    assert!(again.is_there(&fields::BASE));
}

#[test]
fn what_is_written_waits_on_the_page() {
    let mut app = open_page(WIDE);
    app.driver.type_text("Later");
    app.driver.click(&row("one"));
    app.driver.wait(Duration::from_secs(1));
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    assert_eq!(app.written(), "Later");
}

#[test]
fn the_keys_open_the_page_and_then_its_projects() {
    let mut app = open_page(WIDE);
    let keys = match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-n",
        Keyboard::Other => "ctrl-n",
    };
    app.driver.click(&row("one"));
    app.driver.press(keys);
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert!(!app.is_there(&fields::NO_PROJECT));
    app.driver.press(keys);
    app.driver.wait(Duration::from_millis(300));
    assert!(app.is_there(&fields::NO_PROJECT));
}

#[test]
fn on_a_phone_the_button_covers_nothing() {
    let mut app = open_page(PHONE);
    assert!(app.is_there(&names::NEW_WORKSPACE));
    app.driver.click(&shell::MENU_BUTTON);
    app.driver.wait(Duration::from_secs(1));
    app.driver.click(&row("one"));
    app.driver.wait(Duration::from_secs(1));
    app.driver.click(&shell::MENU_BUTTON);
    app.driver.wait(Duration::from_secs(1));
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    app.driver.wait(Duration::from_secs(1));
    assert!(!app.is_there(&shell::SIDEBAR));
    assert!(app.is_there(&names::NEW_WORKSPACE));
}

/// Forks the chat of an agent in `/deep`, whose project is in `/`.
pub(crate) fn fork_to_page(kept: &Rc<Memory>) -> App {
    let mut app = open_forkable(kept);
    let said = json!({ "cwd": "/deep", "model": "large", "currentModeId": "do" });
    let mut agent = agent("a", "one", &said);
    agent.placement = Placement::Project(Box::new(from(json!({
        "projectKey": "repo", "projectName": "repo",
        "checkout": {
            "cwd": "/", "isGit": true, "currentBranch": "mine", "remoteUrl": null,
            "worktreeRoot": "/", "isPaseoOwnedWorktree": false, "mainRepoRoot": null,
        },
    }))));
    app.follow(Told {
        directory: directory(vec![agent]),
        ..told()
    });
    app.asked.take();
    app.driver.click(&chat::fork(ROW));
    app.driver.click(&chat::FORK_IN_WORKSPACE);
    app.driver.wait(Duration::from_millis(16));
    app.provide();
    app
}

/// The names of the files and the like in the box begin with that of the box.
pub(crate) fn said_before(app: &App) -> Name {
    let order = app.asked.page.order.borrow();
    let draft = &order.new.as_ref().expect("an order").draft;
    attached::chip(&format!("composer-{draft}"), "chat_history")
}

#[test]
fn a_fork_goes_on_in_a_new_workspace() {
    let mut app = fork_to_page(&Rc::default());
    assert!(
        app.asked
            .take()
            .contains(&r#"fork a at Message("r")"#.into())
    );
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert!(!app.is_there(&chat::FORK_MENU));
    assert_eq!(app.model(), "Select model (large)");
    app.driver.type_text("Go on");
    app.driver.press("enter");
    let said = said_before(&app);
    assert!(app.is_there(&said));
    {
        let order = app.asked.page.order.borrow();
        let agent = order.new.as_ref().unwrap().agent.as_ref().unwrap();
        assert_eq!(agent.mode.as_deref(), Some("do"));
        assert_eq!(agent.model.as_deref(), Some("large"));
        assert!(matches!(
            &agent.prompt.attachments[..],
            [AgentAttachment::Text(said)] if said.text == "We talked"
        ));
    }
    app.make("two");
    let draft = app.draft();
    assert!(app.is_there(&list::tab(&draft)));
    // If it does not start, it can still go on in the same folder of the new workspace.
    app.finish_order(Err(Failure::TimedOut("It took too long".into())));
    assert_eq!(app.written(), "Go on");
    assert!(app.is_there(&said));
    let folders = app.asked.folders.take();
    assert_eq!(folders.last(), Some(&Some("/trees/two/deep".into())));
}

#[test]
fn a_fork_leaves_what_is_written_for_other_workspaces() {
    let kept = Rc::new(Memory::default());
    let mut app = App::open_again(WIDE, &kept);
    app.follow(told());
    app.driver.type_text("Mine");
    app.driver.click(&row("one"));
    app.driver.wait(Duration::from_secs(1));
    let mut app = fork_to_page(&kept);
    assert_eq!(app.written(), "");
    app.driver.type_text("Go on");
    app.driver.press("enter");
    app.make("two");
    app.finish_order(Ok(Some("new".into())));
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    assert_eq!(app.written(), "Mine");
}

#[test]
fn a_fork_starts_from_the_branch_of_its_agent() {
    let mut app = fork_to_page(&Rc::default());
    let git = Git {
        branch: Some("mine".into()),
        default_base: Some(Some("refs/heads/main".into())),
        ..Git::default()
    };
    let gits = app.asked.page.gits.clone();
    app.driver
        .update(|_, cx| cx.defer(move |cx| tell(&gits, "/", Some(git), cx)));
    app.pick(&fields::PLACE, &fields::NEW_WORKTREE);
    app.driver.click(&composer::CREATE);
    let source = app.source().to_string();
    assert!(source.contains("refs/heads/mine"), "{source}");
}

#[test]
fn a_fork_without_a_project_needs_none_either() {
    let mut app = open_forkable(&Rc::default());
    let mut agent = agent("a", "one", &json!({ "cwd": "/deep" }));
    agent.placement = Placement::Nowhere;
    app.follow(Told {
        directory: directory(vec![agent]),
        ..told()
    });
    app.driver.click(&chat::fork(ROW));
    app.driver.click(&chat::FORK_IN_WORKSPACE);
    app.driver.wait(Duration::from_millis(16));
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert!(!app.is_there(&fields::PLACE));
}
