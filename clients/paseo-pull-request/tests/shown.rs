//! Shows random pull requests, which has to be what the original app shows of them.
//!
//! `clients/compare/record-pull-request.mjs` made them. `PASEO_PULL_REQUEST` names another recording.

use std::{env, fs};

use paseo_git_actions::Forge;
use paseo_protocol::{
    CheckoutCheckDetails, CheckoutCheckDetailsPipelineStagesItemJobsItem, CheckoutPrStatus,
    PullRequestTimelineResponsePayloadItemsItem,
};
use paseo_pull_request::{
    Entry, Folds, ForChat, ForChatKind, Message, Number, PullRequest, Summary, Thread, count,
    duration, entries, job,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    seed: u64,
    now: f64,
    forge: String,
    status: CheckoutPrStatus,
    items: Vec<PullRequestTimelineResponsePayloadItemsItem>,
    folds: Vec<(u64, String, bool)>,
    details: Option<CheckoutCheckDetails>,
    jobs: Vec<CheckoutCheckDetailsPipelineStagesItemJobsItem>,
    shown: Value,
}

fn chat(part: Option<ForChat>) -> Value {
    part.map_or(Value::Null, |part| {
        let kind = match part.kind {
            ForChatKind::Comment => "forge.change_request_comment",
            ForChatKind::Review => "forge.change_request_review",
            ForChatKind::Check => "forge.change_request_check",
        };
        json!([
            kind,
            part.id,
            part.title,
            part.subtitle,
            part.text,
            part.url
        ])
    })
}

fn shown(story: &Story) -> Value {
    let forge = Forge::new(Some(&story.forge));
    let request = PullRequest::read(forge, &story.status, &story.items, story.now);
    let request = request.expect("a pull request");
    let mut folds = Folds::default();
    for (number, id, is_folded) in &story.folds {
        folds.set(Number(*number), id, *is_folded);
    }
    let message = |one: &Message| {
        let part = chat(request.message_for_chat(one));
        let Message {
            id,
            author,
            avatar,
            body,
            age,
            url,
            ..
        } = one;
        json!([id, author, avatar, body, age, url, one.verb(), part])
    };
    let thread = |one: &Thread| {
        json!({
            "id": one.id, "isFolded": folds.is_thread_folded(request.number, one),
            "messages": one.messages().map(message).collect::<Vec<_>>(),
            "isResolved": one.is_resolved(), "isOutdated": one.is_outdated(),
            "place": one.place().map(|place| place.label()),
            "chat": chat(request.thread_for_chat(one)),
        })
    };
    let entry = |one: &Entry| {
        let (root, threads) = match one {
            Entry::Thread(one) => return thread(one),
            Entry::Single(root) => (root, &vec![]),
            Entry::Review { review, threads } => (review, threads),
        };
        json!({
            "id": one.id(), "isFolded": folds.is_folded(request.number, one),
            "message": message(root), "threads": threads.iter().map(thread).collect::<Vec<_>>(),
        })
    };
    let checks: Vec<_> = request
        .checks
        .iter()
        .map(|one| {
            let part = request.check_for_chat(one, story.details.as_ref());
            json!([
                one.name,
                one.workflow,
                one.timing,
                one.url,
                one.is_for_chat(),
                chat(Some(part))
            ])
        })
        .collect();
    let summary = Summary::of(&request.checks);
    let groups: Vec<_> = summary
        .groups
        .iter()
        .map(|group| {
            let names: Vec<_> = group.checks.iter().map(|check| &check.name).collect();
            json!([group.kind.id(), group.label(), names])
        })
        .collect();
    let jobs: Vec<_> = story
        .jobs
        .iter()
        .map(|one| json!([job(one).id(), duration(one)]))
        .collect();
    let counts: Vec<_> = count(story.jobs.iter().map(job))
        .into_iter()
        .map(|(kind, count)| json!([kind.id(), count]))
        .collect();
    json!({
        "request": [
            request.sign(), request.forge.name(), request.title, request.state.label(), request.url,
            request.place(),
        ],
        "checks": checks,
        "summary": [summary.outcome.headline(), summary.detail(), groups],
        "entries": entries(&request.messages).iter().map(entry).collect::<Vec<_>>(),
        "pipeline": request.pipeline.as_ref().map(|one| json!([one.id, one.status, one.url, one.is_active()])),
        "approvals": request.approvals.map(|one| [one.given, one.required]),
        "jobs": [counts, jobs],
    })
}

#[test]
fn the_same_is_shown() {
    let kept = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/original-pull-requests.jsonl"
    );
    let file = env::var("PASEO_PULL_REQUEST").unwrap_or_else(|_| kept.into());
    let stories = fs::read_to_string(file).expect("the recording");
    assert!(!stories.is_empty());
    for line in stories.lines() {
        let story: Story = serde_json::from_str(line).expect("a story");
        let ours = shown(&story);
        for (part, theirs) in story.shown.as_object().expect("the parts") {
            assert_eq!(ours[part], *theirs, "{part} of story {}", story.seed);
        }
    }
}
