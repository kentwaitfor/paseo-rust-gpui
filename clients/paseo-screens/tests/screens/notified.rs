//! What a clicked notice is about.

use paseo_workspaces::AgentKey;

use super::*;

fn seen(app: &mut App) -> Option<String> {
    let screens = app.screens.clone();
    let seen = app.driver.update(|_, cx| screens.read(cx).seen_agent());
    seen.map(|agent| format!("{} on {}", agent.id(), agent.host().0))
}

fn open(app: &mut App, agent: &str) {
    let screens = app.screens.clone();
    let agent = AgentKey::new(HostId("host".into()), AgentId::new(agent));
    app.driver.update(|window, cx| {
        screens.update(cx, |screens, cx| {
            assert!(screens.knows_agent(&agent));
            screens.open_notified_agent(&agent, window, cx);
        });
    });
}

#[test]
fn a_notice_leads_to_the_agent_wherever_it_works() {
    let mut app = App::open(WIDE);
    let none = json!({});
    app.tell(vec![
        agent("a", "one", &none),
        agent("b", "one", &none),
        agent("c", "two", &none),
    ]);
    assert_eq!(seen(&mut app), None);
    for id in ["c", "b", "a"] {
        open(&mut app, id);
        assert_eq!(seen(&mut app), Some(format!("{id} on host")));
        assert!(app.is_there(&agent_tab(id)));
    }
}

#[test]
fn a_notice_leads_to_a_terminal() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    let screens = app.screens.clone();
    app.driver.update(|window, cx| {
        let one = WorkspaceKey {
            host: HostId("host".into()),
            id: "one".into(),
        };
        screens.update(cx, |screens, cx| {
            screens.open_notified_terminal(one, &TerminalId::new("t"), window, cx);
        });
    });
    app.list("one", &["s", "t"]);
    app.driver.wait(Duration::from_millis(150));
    assert_eq!(app.attached(), ["t"]);
    assert_eq!(seen(&mut app), None);
}

#[test]
fn the_same_id_on_another_host_is_another_agent() {
    let mut app = App::open(WIDE);
    app.tell(vec![agent("a", "one", &json!({}))]);
    let screens = app.screens.clone();
    let mut knows = |host: &str| {
        let agent = AgentKey::new(HostId(host.into()), AgentId::new("a"));
        app.driver
            .update(|_, cx| screens.read(cx).knows_agent(&agent))
    };
    assert!(knows("host"));
    assert!(!knows("other"));
}
