//! What the menu of a workspace changes.

use gpui::{px, size};
use std::path::Path;

use paseo_chat_view::names as chat;
use paseo_client::chats::Status;
use paseo_client::directory::{Agent, Shown};
use paseo_screens::{Answer, ChangesWorkspaces, Told};
use paseo_workspaces::{Abilities as WorkspaceAbilities, HostId, WorkspaceKey};
use paseo_workspaces_view::names as list;
use serde_json::json;

use super::{App, Asked, WIDE, agent, agent_tab, agents, directory, directory_in, row};

pub(super) fn key(workspace: &str) -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("host".into()),
        id: workspace.into(),
    }
}

impl ChangesWorkspaces for Asked {
    fn rename_workspace(&self, workspace: &str, title: String) -> Answer<Option<String>> {
        self.note(format!("rename {workspace} to {title}"));
        self.answer(Some(title))
    }

    fn pin_workspace(&self, workspace: &str, is_pinned: bool) -> Answer<()> {
        let what = if is_pinned { "pin" } else { "unpin" };
        self.note(format!("{what} {workspace}"));
        self.answer(())
    }

    fn mark_workspace_read(&self, workspace: &str) -> Answer<()> {
        self.note(format!("read {workspace}"));
        self.answer(())
    }

    fn mark_workspace_unread(&self, workspace: &str) -> Answer<()> {
        self.note(format!("unread {workspace}"));
        self.answer(())
    }
}

impl App {
    /// Chooses something from the menu of a row, after a right click.
    pub(super) fn choose(&mut self, workspace: &str, what: &str) {
        self.driver.right_click(&row(workspace));
        self.settle();
        self.driver.click(&list::menu_item(what, &key(workspace)));
        self.settle();
    }

    pub(super) fn copied(&mut self) -> Option<String> {
        self.driver
            .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
    }

    /// Tells what [`directory`] has, from a daemon that can do everything with a workspace.
    pub(super) fn tell_able(&mut self, agents: Vec<Agent>) {
        self.tell_all_of(directory(agents));
    }

    pub(super) fn tell_all_of(&mut self, directory: Shown) {
        self.follow(Told {
            host: Some("host".into()),
            is_connected: true,
            has_times: true,
            workspaces: WorkspaceAbilities {
                pins: true,
                marks_unread: true,
                archives: true,
                tells_losses: true,
                removes_projects: true,
                opens_folders: true,
            },
            has_labels: true,
            directory,
            ..Told::default()
        });
    }
}

#[test]
fn a_workspace_is_pinned_and_marked_from_its_menu() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    app.asked.take();
    app.choose("two", "pin");
    app.choose("two", "mark-as-unread");
    assert_eq!(app.asked.take(), ["pin two", "unread two"]);
    app.choose("two", "copy-path");
    assert_eq!(app.copied().as_deref(), Some("/"));

    // A daemon that can't do it is not asked.
    app.tell(agents());
    app.driver.right_click(&row("two"));
    app.settle();
    assert!(app.is_there(&list::menu_item("rename", &key("two"))));
    assert!(!app.is_there(&list::menu_item("pin", &key("two"))));
    assert!(!app.is_there(&list::menu_item("mark-as-unread", &key("two"))));
}

#[test]
fn a_folder_opens_in_the_file_manager() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    app.choose("two", "open-folder");
    assert_eq!(app.driver.opened().as_deref(), Some(Path::new("/")));
    assert_eq!(app.message(), None);
}

#[test]
fn only_a_folder_that_is_there_opens() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    for folder in ["/not/there", "src", file] {
        let mut app = App::open(WIDE);
        app.tell_all_of(directory_in(folder, agents(), &["one", "two"]));
        app.choose("two", "open-folder");
        assert_eq!(app.driver.opened(), None, "{folder}");
        assert_eq!(app.message().as_deref(), Some("Couldn't open folder"));
    }
}

#[test]
fn a_title_is_written_in_the_list_or_in_a_sheet() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.asked.take();
    app.choose("two", "rename");
    app.driver.type_text("new");
    app.driver.press("enter");
    app.settle();
    assert_eq!(app.asked.take(), ["rename two to new"]);

    app.driver.resize(size(px(900.), px(800.)));
    app.settle();
    app.choose("one", "rename");
    let sheet = list::rename_sheet(&key("one"));
    assert!(app.is_there(&sheet));
    app.driver.type_text("newer");
    app.driver.press("enter");
    app.settle();
    assert_eq!(app.asked.take(), ["rename one to newer"]);
    assert!(!app.is_there(&sheet));
}

#[test]
fn what_is_marked_unread_is_not_seen_until_the_user_turns_to_it() {
    let mut app = App::open(WIDE);
    let news = json!({ "requiresAttention": true, "attentionReason": "finished" });
    app.tell_able(vec![agent("c", "two", &json!({}))]);
    app.driver.click(&row("two"));
    app.load("c", Status::Ready, true);
    app.asked.take();
    app.choose("two", "mark-as-unread");
    app.tell_able(vec![agent("c", "two", &news)]);
    app.settle();
    assert_eq!(app.asked.take(), ["unread two"]);
    app.driver.click(&chat::CHAT);
    assert_eq!(app.asked.take(), ["seen c"]);
}

/// A mark that the user set belongs to the agent that Paseo chose for it.
#[test]
fn only_the_agent_that_shows_is_seen_when_the_user_comes() {
    let mut app = App::open(WIDE);
    let news = json!({ "requiresAttention": true, "attentionReason": "finished" });
    let done = json!({});
    let of = |newest: &serde_json::Value| vec![agent("c", "two", &done), agent("d", "two", newest)];
    app.tell_able(of(&done));
    app.driver.click(&row("two"));
    app.driver.click(&agent_tab("c"));
    app.load("c", Status::Ready, true);
    app.driver.click(&row("one"));
    app.tell_able(of(&news));
    app.settle();
    app.asked.take();
    app.driver.click(&row("two"));
    app.settle();
    let asked = app.asked.take();
    assert!(
        !asked.iter().any(|one| one.starts_with("seen")),
        "{asked:?}"
    );
    app.driver.click(&agent_tab("d"));
    app.load("d", Status::Ready, true);
    app.settle();
    let asked = app.asked.take();
    assert!(asked.iter().any(|one| one == "seen d"), "{asked:?}");
}
