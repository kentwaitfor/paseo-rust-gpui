//! The list of a workspace's terminals when the daemon refuses to tell of changes.

use paseo_client::directory::Progress;
use paseo_client::terminals::{Place, Terminals};
use serde_json::{Value, json};

use crate::support::Rig;

fn refuse(rig: &mut Rig, kind: &str) {
    let asked = rig.asked(0);
    assert_eq!(asked["type"], kind);
    let refusal = json!({
        "type": "rpc_error",
        "payload": {
            "requestId": asked["requestId"], "requestType": kind, "error": "not now",
            "code": "busy",
        },
    });
    rig.say(0, &refusal);
}

/// Hands on what came since the last time.
fn hear(rig: &mut Rig, terminals: &mut Terminals) {
    let effects = std::mem::take(&mut rig.effects);
    rig.does(|connection, now| {
        for effect in effects {
            terminals.hear(now, connection, effect);
        }
    });
}

#[test]
fn a_refused_list_is_asked_for_by_itself() {
    let place = Place {
        workspace: "here".into(),
        folder: "/".into(),
    };
    for is_answered in [true, false] {
        let mut rig = Rig::connected();
        rig.effects.clear();
        let mut terminals = Terminals::default();
        rig.does(|connection, now| terminals.watch(now, connection, &place));
        refuse(&mut rig, "subscribe_terminals_request");
        hear(&mut rig, &mut terminals);
        assert_eq!(terminals.shown().get(&place).progress, Progress::Loading);

        if is_answered {
            let asked: &Value = rig.asked(0);
            let answer = json!({
                "type": "list_terminals_response",
                "payload": {
                    "requestId": asked["requestId"], "cwd": "/",
                    "terminals": [{ "id": "t", "name": "one", "workspaceId": "here" }],
                },
            });
            rig.say(0, &answer);
        } else {
            refuse(&mut rig, "list_terminals_request");
        }
        hear(&mut rig, &mut terminals);
        let list = terminals.shown().get(&place);
        assert_eq!(list.terminals.len(), usize::from(is_answered));
        assert_eq!(list.progress == Progress::Ready, is_answered);
        assert_eq!(matches!(list.progress, Progress::Failed(_)), !is_answered);
    }
}
