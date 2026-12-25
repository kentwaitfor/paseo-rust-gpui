//! When the card about the setup of worktrees is there.

use paseo_protocol::PaseoConfigRaw;
use paseo_workspaces::{ClosedCards, HostId, SetupPlace, has_setup};
use serde_json::{Value, json};

fn has(settings: Value) -> bool {
    let settings: PaseoConfigRaw = serde_json::from_value(settings).expect("they are settings");
    has_setup(Some(&settings))
}

#[test]
fn only_a_command_is_a_setup() {
    assert!(!has_setup(None));
    for none in [json!(""), json!("  \n"), json!([]), json!(["", " "])] {
        assert!(!has(json!({ "worktree": { "setup": none } })), "{none}");
    }
    assert!(!has(json!({ "worktree": { "teardown": "make clean" } })));
    assert!(has(json!({ "worktree": { "setup": "npm ci" } })));
    assert!(has(json!({ "worktree": { "setup": ["", "npm ci"] } })));
}

#[test]
fn closed_cards_are_kept_as_paseo_keeps_them() {
    let place = |project: &str| SetupPlace {
        host: HostId("host".into()),
        project: project.into(),
        folder: "/work".into(),
    };
    let mut closed = ClosedCards::from_text("not a list");
    assert_eq!(closed, ClosedCards::default());
    closed.close(&place("one"));
    closed.close(&place("two"));
    closed.close(&place("one"));
    let text = r#"["worktree-setup-missing:host:one","worktree-setup-missing:host:two"]"#;
    assert_eq!(closed.to_text(), text);
    let closed = ClosedCards::from_text(text);
    assert!(closed.has(&place("two")) && !closed.has(&place("three")));
}
