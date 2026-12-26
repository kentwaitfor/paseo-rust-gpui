//! Offers the Git actions of random repositories, which have to be those of the original app.
//!
//! `clients/compare/record-git-actions.mjs` made them. `PASEO_GIT_ACTIONS` names another recording.

use std::collections::HashMap;
use std::{env, fs};

use paseo_git_actions::{Action, Archiving, Hosting, Offer, Progress, Repository, Ship, Situation};
use paseo_protocol::{CheckoutPrStatusResponsePayload, CheckoutStatusResponsePayload};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Story {
    seed: u64,
    status: CheckoutStatusResponsePayload,
    request: Option<CheckoutPrStatusResponsePayload>,
    does: HashMap<String, String>,
    archive: String,
    shipped: bool,
    ships: String,
    sets_auto_merge: bool,
    offered: Value,
}

fn plain(offer: &Offer) -> Value {
    let status = match offer.progress {
        Progress::Idle => "idle",
        Progress::Running => "pending",
        Progress::Done => "success",
    };
    let Offer {
        label,
        running,
        done,
        ..
    } = offer;
    let (is_disabled, refusal) = (offer.is_disabled, &offer.refusal);
    json!([
        offer.action.id(),
        label,
        running,
        done,
        is_disabled,
        status,
        refusal,
        offer.starts_group
    ])
}

#[test]
fn the_same_is_offered() {
    let kept = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/original-offers.jsonl");
    let file = env::var("PASEO_GIT_ACTIONS").unwrap_or_else(|_| kept.into());
    let stories = fs::read_to_string(file).expect("the recording");
    assert!(!stories.is_empty());
    for line in stories.lines() {
        let story: Story = serde_json::from_str(line).expect("a story");
        let hosting = story
            .request
            .as_ref()
            .map(|told| Hosting::from(&told.into()));
        let hosting = hosting.unwrap_or_default();
        let progress = |action: Action| {
            let id = match action {
                Action::Request => "create-pr",
                other => other.id(),
            };
            match story.does.get(id).map(String::as_str) {
                Some("pending") => Progress::Running,
                Some(_) => Progress::Done,
                None => Progress::Idle,
            }
        };
        let actions = Repository::of(&(&story.status).into()).map(|repository| {
            let situation = Situation {
                repository: &repository,
                hosting: &hosting,
                sets_auto_merge: story.sets_auto_merge,
                ship: match story.ships.as_str() {
                    "merge" => Ship::Merge,
                    _ => Ship::Request,
                },
                has_shipped: story.shipped,
                archiving: match story.archive.as_str() {
                    "ready" => Archiving::Possible,
                    "running" => Archiving::Running { is_shown: true },
                    _ => Archiving::Impossible,
                },
            };
            situation.actions(progress)
        });
        let actions = actions.unwrap_or_default();
        let offered = json!({
            "first": actions.first.as_ref().map(plain),
            "others": actions.others.iter().map(plain).collect::<Vec<_>>(),
        });
        assert_eq!(offered, story.offered, "in story {}", story.seed);
    }
}
