//! To which chat something from beside it goes.

use paseo_workspaces::{HostId, Side, Subject, Tabs, WorkspaceKey};

fn tabs() -> Tabs {
    Tabs::new(WorkspaceKey {
        host: HostId("host".into()),
        id: "one".into(),
    })
}

fn agent(id: &str) -> Subject {
    Subject::Agent(id.into())
}

fn file(path: &str) -> Subject {
    Subject::File(path.into())
}

#[test]
fn the_chat_in_the_pane_with_the_focus_comes_first() {
    let mut tabs = tabs();
    assert_eq!(tabs.paned().near_chat(), None);
    tabs.go_to(agent("a"));
    let left = tabs.paned().panes().focused().clone();
    tabs.split(&left, Side::Right).unwrap();
    tabs.go_to(agent("b"));
    assert_eq!(tabs.paned().near_chat(), Some(&agent("b")));
    // A terminal is not a chat, so another pane has to have one.
    tabs.go_to(Subject::Terminal("t".into()));
    assert_eq!(tabs.paned().near_chat(), Some(&agent("a")));
    tabs.focus_pane(&left);
    tabs.go_to(Subject::Terminal("u".into()));
    assert_eq!(tabs.paned().near_chat(), None, "nobody sees a chat");
}

#[test]
fn a_file_belongs_to_the_chat_from_which_it_was_opened() {
    let mut tabs = tabs();
    tabs.go_to(agent("a"));
    tabs.go_to_from(&agent("a"), file("a.rs"));
    assert_eq!(tabs.paned().near_chat(), Some(&agent("a")));
    tabs.go_to(file("b.rs"));
    assert_eq!(tabs.paned().near_chat(), None);
    tabs.go_to(Subject::Draft("new".into()));
    let draft = Subject::Draft("new".into());
    assert_eq!(tabs.paned().near_chat(), Some(&draft));
}
