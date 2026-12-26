use paseo_settings::project::has_setup;
use serde_json::json;

#[test]
fn only_a_command_is_a_setup() {
    for setup in [json!("npm ci"), json!(["", "npm ci"])] {
        assert!(has_setup(&json!({ "worktree": { "setup": setup } })));
    }
    for setup in [json!(" \n"), json!([]), json!([" ", 1]), json!(null)] {
        assert!(!has_setup(&json!({ "worktree": { "setup": setup } })));
    }
    assert!(!has_setup(&json!({ "worktree": "npm ci" })));
    assert!(!has_setup(&json!({})));
}
