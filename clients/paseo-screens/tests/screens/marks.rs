//! What marks say of workspaces, and whose agents a workspace shows.

use paseo_ui::storage::Storage;
use paseo_workspaces::{GroupKey, ProjectKey, State};

use super::changing::key;
use super::*;

fn project() -> GroupKey {
    GroupKey::Project(ProjectKey(r#"["host","repo"]"#.into()))
}

fn does(id: &str, workspace: &str, what: &Value) -> Agent {
    agent(id, workspace, what)
}

#[test]
fn a_closed_project_shows_its_most_urgent_state() {
    let mut app = App::open(WIDE);
    let quiet = json!({});
    let works = |id: &str, workspace: &str| Agent {
        turn: Turn::Open(OpenTurn::default()),
        ..does(id, workspace, &json!({ "status": "running" }))
    };
    let asks = json!({ "requiresAttention": true, "attentionReason": "permission",
        "pendingPermissions": [{ "id": "p", "provider": "mock", "name": "Bash", "kind": "tool" }] });
    let shows = |app: &mut App, state| app.is_there(&list::project_state(Some(state)));
    app.tell(vec![does("a", "one", &quiet), does("c", "two", &quiet)]);
    app.driver.click(&list::group_header(&project()));
    app.settle();
    assert!(!app.is_there(&row("one")));
    assert!(app.is_there(&list::project_state(None)));

    app.tell(vec![works("a", "one"), does("c", "two", &quiet)]);
    assert!(shows(&mut app, State::Running));
    app.tell(vec![works("a", "one"), does("c", "two", &asks)]);
    assert!(shows(&mut app, State::NeedsInput));
    assert!(!shows(&mut app, State::Running));

    app.driver.click(&list::group_header(&project()));
    app.settle();
    assert!(app.is_there(&list::project_state(None)), "its rows tell it");
    for state in [State::Running, State::NeedsInput] {
        assert!(app.is_there(&list::status(state)), "{state:?}");
    }
}

#[test]
fn a_row_that_waits_is_as_high_as_before() {
    let mut app = App::open(WIDE);
    let height = |app: &mut App| app.driver.find(&row("one")).expect("a row").size.height;
    app.tell(vec![does("a", "one", &json!({}))]);
    let before = height(&mut app);
    let waits = does("a", "one", &json!({ "waitingOn": 2 }));
    let mut directory = directory_with(vec![waits], &["one"]);
    let mut own = directory.workspaces.iter().next().expect("one").clone();
    own.waiting_on = Some(2);
    directory.workspaces = Workspaces::new(directory.workspaces.projects().cloned(), [own]);
    app.tell_all_of(directory);
    assert!(app.is_there(&list::status(State::Waiting)));
    assert!(app.is_there(&list::waiting_count(&key("one"))));
    assert_eq!(height(&mut app), before);
}

/// A layout from the last time has a tab for an agent that is in another workspace now.
#[test]
fn a_kept_tab_of_an_agent_of_another_workspace_goes() {
    let kept = Rc::new(Memory::default());
    let tab = |id: &str| {
        let target = json!({ "kind": "agent", "agentId": id });
        json!({ "tabId": format!("agent_{id}"), "target": target, "createdAt": 0 })
    };
    let main = json!({ "id": "main", "tabs": [tab("c"), tab("a")] });
    let layout = json!({ "root": { "kind": "pane", "pane": main }, "focusedPaneId": "main" });
    let state = json!({
        "layoutByWorkspace": { "host:two": layout },
        "pinnedAgentIdsByWorkspace": { "host:two": ["a"] },
    });
    let text = json!({ "state": state, "version": 2 }).to_string();
    kept.write("workspace-layout-state", &text);

    let mut app = App::open_again(WIDE, &kept);
    app.tell(vec![
        does("a", "one", &json!({})),
        does("c", "two", &json!({})),
    ]);
    for (workspace, own, other) in [("two", "c", "a"), ("one", "a", "c")] {
        app.driver.click(&row(workspace));
        app.settle();
        assert!(app.is_there(&agent_tab(own)), "{workspace}");
        assert!(!app.is_there(&agent_tab(other)), "{workspace}");
    }
}
