//! Plays random stories about older rows that the original app played, and has to do the same.
//!
//! `clients/compare/record-older.mjs` made them.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use paseo_chat::{Around, Display, Older, Placed, Reach, Seen, Window, show};
use paseo_client::chat::{Content, Place, Prompt, Reply, Row, Rows, Time};
use paseo_client::time::Moment;
use serde::Deserialize;

#[derive(Deserialize)]
struct Story {
    loading: Loading,
    widening: Widening,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Loading {
    is_visible: bool,
    steps: Vec<LoadingStep>,
}

#[derive(Deserialize)]
struct LoadingStep {
    action: String,
    millis: Option<u64>,
    seen: Option<OriginalSeen>,
    after: After,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OriginalSeen {
    from_start: f32,
    is_underfilled: bool,
    has_older: bool,
    is_loading: bool,
    is_ready: bool,
    first: i64,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct After {
    status: String,
    is_visible: bool,
    asked: u32,
}

#[derive(Deserialize)]
struct Widening {
    steps: Vec<WideningStep>,
}

#[derive(Deserialize)]
struct WideningStep {
    /// The ID, the turn, and whether it is a prompt.
    rows: Vec<String>,
    action: String,
    id: Option<String>,
    did: bool,
    before: usize,
    after: usize,
}

impl From<OriginalSeen> for Seen {
    fn from(seen: OriginalSeen) -> Self {
        Self {
            from_start: seen.from_start,
            is_underfilled: seen.is_underfilled,
            has_older: seen.has_older,
            is_loading: seen.is_loading,
            is_ready: seen.is_ready,
            reach: Reach {
                first: Some(Place {
                    epoch: "e".into(),
                    seq: seen.first,
                }),
                hidden: 0,
            },
        }
    }
}

fn moment(now: Duration) -> Moment {
    Moment {
        steady: now,
        wall: now,
    }
}

fn play_loading(story: Loading, at: &str) {
    let mut older = Older::new(story.is_visible);
    let mut now = Duration::ZERO;
    let mut asked = 0;
    for (number, step) in story.steps.into_iter().enumerate() {
        let seen = step.seen.map(Seen::from);
        let seen = seen.as_ref();
        let asks = match &*step.action {
            "update" => older.update(seen, moment(now)),
            "scrolledUp" => older.scrolled_up(seen, moment(now)),
            "drawn" => older.drawn(seen, moment(now)),
            "loaded" | "failed" => older.loaded(step.action == "loaded", seen, moment(now)),
            "reveal" => {
                older.reveal();
                false
            }
            "wait" => {
                let end = now + Duration::from_millis(step.millis.unwrap());
                while let Some(next) = older.wake_at().filter(|next| *next <= end) {
                    older.tick(seen, moment(next));
                }
                now = end;
                false
            }
            _ => false,
        };
        asked += u32::from(asks);
        let after = After {
            status: format!("{:?}", older.status()).to_lowercase(),
            is_visible: older.is_visible(),
            asked,
        };
        let action = step.action;
        assert_eq!(
            after, step.after,
            "{at}, loading {number}, {action}: here on the left"
        );
    }
}

fn placed(rows: &[String]) -> Vec<Placed> {
    let rows = rows.iter().map(|row| {
        let parts: Vec<_> = row.split(',').collect();
        let content = if parts[2] == "true" {
            Content::Prompt(Prompt::default())
        } else {
            Content::Reply(Reply {
                text: "a".into(),
                message_id: None,
            })
        };
        Arc::new(Row {
            id: parts[0].into(),
            turn: (!parts[1].is_empty()).then(|| parts[1].into()),
            time: Time(0),
            position: None,
            metrics: vec![],
            content,
        })
    });
    let rows = Rows {
        settled: rows.collect(),
        live: vec![],
    };
    let none = HashSet::new();
    let around = Around {
        display: Display::Full,
        shows_thoughts: false,
        turn: None,
        waits_for_permission: false,
        opened: &none,
        kept: &none,
    };
    show(&rows, &around).placed
}

fn play_widening(story: Widening, at: &str) {
    let mut window = Window::default();
    for (number, step) in story.steps.into_iter().enumerate() {
        let settled = placed(&step.rows);
        let before = window.start(&settled);
        let did = match (&*step.action, step.id) {
            ("widen", _) => window.widen(&settled),
            ("reveal", Some(id)) => window.reveal(&settled, &id),
            _ => false,
        };
        let own = (before, did, window.start(&settled));
        let original = (step.before, step.did, step.after);
        assert_eq!(own, original, "{at}, widening {number}: here on the left");
    }
}

fn play_all(stories: &str) {
    let mut count = 0;
    for story in stories.lines() {
        let at = format!("story {count}");
        let story: Story = serde_json::from_str(story).unwrap();
        play_loading(story.loading, &at);
        play_widening(story.widening, &at);
        count += 1;
    }
    assert!(count > 0);
}

#[test]
fn older_rows_come_as_in_the_original() {
    play_all(include_str!("original-older.jsonl"));
}

#[test]
#[ignore = "needs new stories in PASEO_OLDER"]
fn they_do_in_a_new_story() {
    let file = std::env::var("PASEO_OLDER").expect("PASEO_OLDER names a file");
    play_all(&std::fs::read_to_string(file).unwrap());
}
