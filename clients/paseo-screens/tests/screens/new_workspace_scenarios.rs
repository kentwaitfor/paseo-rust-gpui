//! The page for a new workspace, as Paseo's own browser tests go through it.

use paseo_protocol::CreationSnapshotWorkspace;
use paseo_ui::storage::Storage;
use paseo_workspaces::{GroupKey, ProjectKey};
use paseo_workspaces_view::new_workspace::names as fields;

use super::new_workspace::{open_page, told};
use super::*;

fn key(project: &str) -> ProjectKey {
    ProjectKey(json!(["host", project]).to_string())
}

/// The workspace "one" is in "repo", "two" in "other", and "loose" in none.
fn told_of_projects() -> Told {
    told_of(&["one", "two", "loose"])
}

/// The same projects, with only these workspaces.
fn told_of(workspaces: &[&str]) -> Told {
    let project = |id: &str, folder: &str| {
        from(json!({
            "projectId": id, "projectDisplayName": id, "projectRootPath": folder,
            "projectKind": "git", "projectCustomName": null,
        }))
    };
    let workspace = |id: &str, project: Option<&str>, folder: &str| {
        from(json!({
            "id": id, "projectId": project, "projectDisplayName": project.unwrap_or_default(),
            "projectCustomName": null, "projectRootPath": folder, "workspaceDirectory": folder,
            "projectKind": "git", "workspaceKind": "local_checkout", "name": id,
            "status": "done", "statusEnteredAt": null, "activityAt": null, "diffStat": null,
            "archivingAt": null, "scripts": [], "createdAt": TIME,
        }))
    };
    let all = [
        workspace("one", Some("repo"), "/"),
        workspace("two", Some("other"), "/other"),
        workspace("loose", None, "/loose"),
    ];
    Told {
        directory: Shown {
            workspaces: Workspaces::new(
                [project("repo", "/"), project("other", "/other")],
                all.into_iter()
                    .filter(|own: &CreationSnapshotWorkspace| workspaces.contains(&&*own.id)),
            ),
            ..directory(agents())
        },
        ..told()
    }
}

fn open_with_projects() -> App {
    let mut app = App::open(WIDE);
    app.follow(told_of_projects());
    app.provide();
    app
}

const NEW_WORKSPACE: &str = if cfg!(target_os = "macos") {
    "cmd-n"
} else {
    "ctrl-n"
};

impl App {
    /// The chat of an agent that can work in the modes "ask" and "do".
    fn with_modes() -> Self {
        let mut app = Self::open(WIDE);
        let modes = json!([{ "id": "ask", "label": "Ask" }, { "id": "do", "label": "Do" }]);
        let modes = json!({ "currentModeId": "ask", "availableModes": modes });
        app.follow(Told {
            directory: directory(vec![agent("a", "one", &modes)]),
            ..told()
        });
        app.driver.click(&row("one"));
        app.load("a", Status::Ready, true);
        app.provide();
        app
    }

    /// The one with a check in the list: a project, none, or "?" if nothing is chosen.
    fn project(&mut self) -> &'static str {
        self.leave_the_list();
        self.driver.click(&fields::PROJECT);
        self.driver.wait(Duration::from_millis(300));
        let all = [
            ("repo", fields::project(&key("repo"))),
            ("other", fields::project(&key("other"))),
            ("none", fields::NO_PROJECT),
        ];
        let chosen = all.into_iter().find(|(_, name)| {
            let row = self.driver.heard(name);
            row.is_some_and(|row| row.is_selected)
        });
        self.driver.press("escape");
        self.driver.wait(Duration::from_millis(300));
        chosen.map_or("?", |(id, _)| id)
    }

    fn mode(&mut self) -> String {
        let heard = self.driver.heard(&composer::MODE).expect("a button");
        heard.label.unwrap_or_default()
    }

    /// What is kept for the next new agent.
    fn last_used(&mut self) -> Value {
        let name = paseo_composer::LastUsed::NAME;
        let kept = self.driver.update(|_, cx| storage(cx).read(name));
        kept.map_or(Value::Null, |kept| serde_json::from_str(&kept).unwrap())
    }
}

#[test]
fn another_project_leaves_the_text_and_brings_the_caret_back() {
    let mut app = open_with_projects();
    app.driver.click(&row("one"));
    app.driver.press(NEW_WORKSPACE);
    app.driver.type_text("Keep me");
    app.leave_the_list();
    app.pick(&fields::PROJECT, &fields::project(&key("other")));
    assert!(app.driver.has_focus(&composer::TEXT));
    assert_eq!(app.written(), "Keep me");
    assert_eq!(app.project(), "other");
}

#[test]
fn the_page_is_for_the_project_that_is_open() {
    let mut app = open_with_projects();
    app.driver.click(&row("two"));
    app.driver.press(NEW_WORKSPACE);
    assert_eq!(app.project(), "other");
    app.driver.click(&row("one"));
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    assert_eq!(app.project(), "repo");
    app.driver.click(&row("loose"));
    app.driver.press(NEW_WORKSPACE);
    assert_eq!(app.project(), "none");
    assert!(!app.is_there(&fields::PLACE));
}

#[test]
fn a_project_in_the_list_wins_over_an_earlier_choice() {
    let mut app = open_with_projects();
    let add = |project: &str| list::group_add(&GroupKey::Project(key(project)));
    app.driver.click(&add("repo"));
    app.leave_the_list();
    app.pick(&fields::PROJECT, &fields::project(&key("other")));
    assert_eq!(app.project(), "other");
    app.driver.click(&row("one"));
    app.driver.click(&add("repo"));
    assert_eq!(app.project(), "repo");
    app.driver.click(&add("other"));
    assert_eq!(app.project(), "other");
    app.driver.click(&list::group_add(&GroupKey::NoProject));
    assert_eq!(app.project(), "none");
}

#[test]
fn the_page_stays_if_the_last_workspace_is_archived() {
    let mut app = open_with_projects();
    app.driver.click(&row("two"));
    app.driver.press(NEW_WORKSPACE);
    app.driver.type_text("Keep me");
    app.follow(told_of(&["one", "loose"]));
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert_eq!(app.written(), "Keep me");
    assert_eq!(app.project(), "other");
}

#[test]
fn what_is_written_meanwhile_stays_when_the_workspace_is_there() {
    let mut app = open_page(WIDE);
    app.pick_first_model();
    app.driver.type_text("First");
    app.driver.press("enter");
    app.driver.click(&row("one"));
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    app.driver.click(&composer::TEXT);
    let all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    app.driver.press(all);
    app.driver.type_text("Newer");
    app.make("three");
    app.finish_order(Ok(Some("new".into())));
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert_eq!(app.written(), "Newer");
    app.driver.click(&row("one"));
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    assert_eq!(app.written(), "Newer");
}

#[test]
fn the_large_box_closes_and_can_open_again_while_the_workspace_is_made() {
    let kept = Rc::new(Memory::default());
    let last = json!({
        "provider": "mock", "providerPreferences": { "mock": { "model": "small" } },
    });
    kept.write(paseo_composer::LastUsed::NAME, &last.to_string());
    let mut app = App::open_again(PHONE, &kept);
    app.follow(told());
    app.provide();
    app.driver.click(&composer::TEXT);
    app.driver
        .press("o n e shift-enter shift-enter shift-enter x");
    app.driver.click(&composer::ENLARGE);
    assert!(app.is_there(&composer::LARGE));
    app.driver.click(&composer::CREATE);
    assert!(!app.is_there(&composer::LARGE));
    assert_eq!(app.first_message().as_deref(), Some("one\n\n\nx"));
    assert_eq!(app.written(), "one\n\n\nx");
    assert!(app.is_there(&composer::SPINNER));

    assert!(app.asked.page.was_ordered());
    app.driver.click(&composer::ENLARGE);
    assert!(app.is_there(&composer::LARGE));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("more");
    assert_eq!(app.written(), "one\n\n\nx");
    assert!(app.is_there(&composer::SPINNER));
    app.driver.click(&composer::CREATE);
    assert!(!app.asked.page.was_ordered());
}

#[test]
fn the_keys_for_the_mode_leave_the_agent_behind_the_page_alone() {
    let mut app = App::with_modes();
    app.driver.press(NEW_WORKSPACE);
    app.provide();
    app.pick_first_model();
    app.asked.take();
    app.driver.click(&composer::TEXT);
    let before = app.mode();
    app.driver.press("shift-tab");
    assert_ne!(app.mode(), before);
    let asked = app.asked.take();
    let chosen = asked.iter().any(|asked| asked.starts_with("choose"));
    assert!(!chosen, "{asked:?}");
}

#[test]
fn what_is_chosen_for_an_agent_counts_for_the_next_one() {
    let mut app = App::with_modes();
    app.driver.click(&composer::TEXT);
    app.driver.press("shift-tab");
    let last = app.last_used();
    assert_eq!(last["provider"], "mock");
    assert_eq!(last["providerPreferences"]["mock"]["mode"], "do");
    app.pick_first_model();
    let last = app.last_used();
    assert_eq!(last["providerPreferences"]["mock"]["model"], "small");

    app.driver.press(NEW_WORKSPACE);
    app.provide();
    assert_eq!(app.model(), "Select model (small)");
    assert!(app.mode().contains("Do"), "{}", app.mode());
}

#[test]
fn a_model_that_the_daemon_refuses_does_not_count() {
    let mut app = App::with_modes();
    app.asked.is_broken.set(true);
    app.pick_first_model();
    assert_eq!(app.last_used(), Value::Null);
}

#[test]
fn the_same_model_is_there_for_the_next_workspace() {
    let mut app = open_page(WIDE);
    app.pick_first_model();
    for id in ["three", "four"] {
        app.driver.click(&composer::TEXT);
        app.driver.type_text("Go");
        app.driver.press("enter");
        app.make(id);
        app.finish_order(Ok(Some(format!("agent-{id}"))));
        app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
        app.provide();
        assert_eq!(app.model(), "Select model (small)");
    }
}

#[test]
fn a_model_comes_back_with_its_provider() {
    let mut app = open_page(WIDE);
    app.pick_first_model();
    app.driver.click(&row("one"));
    app.provide_as("unavailable", "/");
    app.driver.click(&shell::SIDEBAR_NEW_WORKSPACE);
    app.provide_as("unavailable", "/");
    assert!(!app.model().contains("Loading"), "{}", app.model());
    app.provide();
    assert_eq!(app.model(), "Select model (small)");
}

#[test]
fn an_older_daemon_has_to_be_updated_for_a_workspace_without_a_project() {
    let mut app = App::open(WIDE);
    let mut nothing = directory(vec![]);
    nothing.workspaces = Workspaces::new([], []);
    app.follow(Told {
        adds_loose_workspaces: false,
        directory: nothing,
        ..told()
    });
    app.provide();
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert_eq!(app.project(), "?");
    app.driver.click(&composer::CREATE);
    let why = app.driver.heard(&composer::ERROR).expect("a message").label;
    let update = "Update the host to start a workspace with no project.";
    assert_eq!(why.as_deref(), Some(update));
}
