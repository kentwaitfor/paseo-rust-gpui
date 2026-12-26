//! Picks out workspaces in random ways, which has to give the same as the original app.
//!
//! `clients/compare/record-selecting.mjs` made them.

use paseo_workspaces::{HostId, Selection, WorkspaceKey};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Story {
    first: String,
    steps: Vec<Stepped>,
}

#[derive(Deserialize)]
struct Stepped {
    /// What the user does, with whom, and what is to see then.
    step: Vec<Value>,
    picked: Vec<String>,
}

fn key(id: &str) -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("host".into()),
        id: id.into(),
    }
}

fn keys(ids: &[String]) -> Vec<WorkspaceKey> {
    ids.iter().map(|id| key(id)).collect()
}

#[test]
fn the_same_workspaces_are_picked_as_in_the_original() {
    let mut count = 0;
    for (story, line) in include_str!("original-selecting.jsonl").lines().enumerate() {
        let Story { first, steps } = serde_json::from_str(line).unwrap();
        let mut selection = Selection::new(key(&first));
        for (at, Stepped { step, picked }) in steps.into_iter().enumerate() {
            let all =
                |at: usize| -> Vec<String> { serde_json::from_value(step[at].clone()).unwrap() };
            let own = |at: usize| key(step[at].as_str().unwrap());
            match step[0].as_str().unwrap() {
                "toggle" => selection.toggle(&own(1)),
                "range" => selection.extend_to(&own(1), &keys(&all(2))),
                "keep" => selection.keep(|own| all(1).contains(&own.id)),
                other => panic!("{other}"),
            }
            assert_eq!(
                selection.picked(),
                keys(&picked),
                "story {story}, step {at}"
            );
        }
        count += 1;
    }
    assert_eq!(count, 60);
}
