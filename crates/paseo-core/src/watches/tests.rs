use serde_json::json;

use super::*;

const URL: &str = "https://github.com/owner/repo/pull/42";

fn s(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn check(id: &str, state: CheckState) -> Check {
    Check {
        id: id.into(),
        name: format!("check \"{id}\""),
        state,
        url: (id != "plain").then(|| format!("https://ci.example/{id}")),
    }
}

fn snapshot(commit: &str, checks: Vec<Check>) -> Snapshot {
    Snapshot {
        status: Status {
            state: State::Open,
            head_sha: commit.into(),
            checks_state: CheckState::of_all(&checks),
            checks,
            review_decision: None,
        },
        activity: vec![],
    }
}

fn comment(id: &str, at: &str) -> Activity {
    Activity {
        id: id.into(),
        kind: ActivityKind::Comment,
        url: format!("{URL}#{id}"),
        updated_at: Some(at.into()),
        message: None,
    }
}

fn watcher(agent: &str) -> Watcher {
    Watcher {
        agent: agent.into(),
        started_at: Some("then".into()),
        token: String::new(),
    }
}

fn watched(first: Snapshot, agents: &[&str]) -> Watches {
    let mut watches = Watches::default();
    for agent in agents {
        watches.watch("github", URL, Some(first.clone()), watcher(agent));
    }
    watches
}

/// The events for an agent after this, from a look at the time `now`.
fn events(watches: &mut Watches, next: &Snapshot, now: u64, agent: &str) -> Vec<String> {
    let is_late = watches.is_overdue(URL, s(now));
    watches.see(URL, next, is_late, s(now), || format!("d{now}"));
    let digest = watches.digest(URL);
    let recipients = digest.into_iter().flat_map(|digest| &digest.recipients);
    let mut own = recipients.filter(|one| one.agent == agent);
    own.next().map_or(vec![], |one| one.events.clone())
}

#[test]
fn checks_are_told_once() {
    use CheckState::{Failed, Passed, Pending};
    let news = |before: &Snapshot, next: &Snapshot| {
        events(&mut watched(before.clone(), &["a"]), next, 0, "a")
    };
    let runs = snapshot("c1", vec![check("1", Pending), check("plain", Pending)]);
    let one_failed = snapshot("c1", vec![check("1", Failed), check("plain", Pending)]);
    let both_failed = snapshot("c1", vec![check("1", Failed), check("plain", Failed)]);
    let settled = snapshot("c1", vec![check("1", Failed), check("plain", Passed)]);
    let failed = r#"Check failed on c1: "check \"1\"" (https://ci.example/1)"#;
    let plain = r#"Check failed on c1: "check \"plain\"""#;
    assert_eq!(news(&runs, &one_failed), [failed]);
    assert_eq!(news(&one_failed, &one_failed), [""; 0]);
    assert_eq!(news(&one_failed, &both_failed), [plain]);
    assert_eq!(
        news(&one_failed, &settled),
        ["Checks settled with failures on c1."]
    );
    assert_eq!(news(&settled, &settled), [""; 0]);

    let half = snapshot("c1", vec![check("1", Passed), check("plain", Pending)]);
    let passed = snapshot("c1", vec![check("1", Passed), check("plain", Passed)]);
    assert_eq!(news(&runs, &half), [""; 0]);
    assert_eq!(news(&half, &passed), ["Checks passed on c1."]);
    assert_eq!(news(&passed, &passed), [""; 0]);
    let later = snapshot("c2", passed.status.checks.clone());
    assert_eq!(news(&passed, &later), ["Checks passed on c2."]);
    let failed_again = snapshot("c2", vec![check("1", Failed)]);
    assert_eq!(news(&one_failed, &failed_again).len(), 1);
    assert_eq!(
        news(&passed, &snapshot("c2", vec![check("1", Pending)])),
        [""; 0]
    );
}

#[test]
fn comments_are_told_when_they_are_new_or_changed() {
    let mut first = snapshot("c", vec![]);
    first.activity = vec![comment("old", "1")];
    let mut watches = watched(first.clone(), &["a"]);
    assert_eq!(events(&mut watches, &first, 0, "a"), [""; 0]);
    let removed = Activity {
        updated_at: None,
        kind: ActivityKind::MergeQueueRemoval,
        message: Some("Removed.".into()),
        ..comment("gone", "")
    };
    first.activity = vec![comment("old", "2"), comment("new", "1"), removed];
    let told = [
        format!("Updated comment: {URL}#old"),
        format!("New comment: {URL}#new"),
        "Removed.".to_owned(),
    ];
    assert_eq!(events(&mut watches, &first, 1, "a"), told);
    // Nothing is told twice.
    assert_eq!(events(&mut watches, &first, 2, "a"), told);
    assert_eq!(text(URL, &told[2..]).lines().last(), Some("Removed."));
}

#[test]
fn what_an_older_paseo_did_not_save_is_told_in_one_line() {
    let old = json!({
        "url": URL,
        "snapshot": {
            "state": "open", "headSha": "c", "checksState": "neutral", "checks": [], "reviewDecision": null,
        },
        "seenActivity": ["one", "two"],
        "watchers": [{ "agentId": "a" }],
    });
    let saved: Saved = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(serde_json::to_value(&saved).unwrap(), old);
    let mut watches = Watches::default();
    watches.restore(saved.watched, true);
    let mut next = snapshot("c", vec![]);
    next.activity = vec![comment("one", "1"), comment("two", "1"), comment("3", "1")];
    let told = events(&mut watches, &next, 0, "a");
    assert_eq!(told[0], format!("New comment: {URL}#3"));
    assert!(told[1].starts_with("Existing review activity reconciled"));
    assert_eq!(told.len(), 2);
    next.activity = vec![comment("one", "2")];
    let updated = format!("Updated comment: {URL}#one");
    assert_eq!(events(&mut watches, &next, 1, "a")[2..], [updated]);
}

#[test]
fn news_waits_for_more_but_not_longer_than_from_its_start() {
    let mut watches = watched(snapshot("c", vec![]), &["a"]);
    let mut next = snapshot("c", vec![]);
    next.activity.push(comment("1", "1"));
    events(&mut watches, &next, 10, "a");
    assert_eq!(watches.next(), Some(s(40)));
    watches.watch("github", URL, None, watcher("b"));
    next.activity.push(comment("2", "1"));
    assert_eq!(events(&mut watches, &next, 39, "a").len(), 2);
    let digest = watches.digest(URL).unwrap().clone();
    assert_eq!(digest.id, "d10");
    assert_eq!(digest.message("a"), "change-request-digest:d10:a");
    let second = [format!("New comment: {URL}#2")];
    assert_eq!(digest.recipients[1].events, second);
    assert!(watches.due(Some(s(39))).is_empty());
    assert_eq!(watches.due(Some(s(40))), [URL]);

    // Only one of them got it, so the other one gets it with later news and another name.
    let failed = digest.recipients[1..].to_vec();
    watches.sent(URL, failed.clone(), s(40), "again".into());
    assert_eq!(watches.digest(URL).unwrap().id, "again");
    assert_eq!(watches.next(), Some(s(70)));
    watches.sent(URL, failed, s(70), "never".into());
    assert_eq!(watches.digest(URL).unwrap().id, "again");
    // What is late goes first. If that fails, the new news starts another time.
    next.activity.push(comment("3", "1"));
    assert_eq!(events(&mut watches, &next, 100, "b").len(), 2);
    assert_eq!(watches.digest(URL).unwrap().id, "d100");
    assert_eq!(watches.next(), Some(s(130)));
    watches.sent(URL, vec![], s(130), "none".into());
    assert_eq!((watches.next(), watches.digest(URL)), (None, None));
}

#[test]
fn the_end_of_a_pull_request_is_the_last_news() {
    let mut watches = watched(snapshot("c", vec![]), &["a", "b"]);
    let mut closed = snapshot("c", vec![]);
    closed.status.state = State::Closed;
    assert_eq!(
        events(&mut watches, &closed, 0, "a"),
        ["Change request closed."]
    );
    assert!(watches.all().is_empty());
    let saved = watches.saved();
    assert_eq!(saved.len(), 1);
    assert!(saved[0].watched.watchers.is_empty());
    assert_eq!(saved[0].pending_digest.as_ref(), watches.digest(URL));

    // It is open again, and somebody else comes and goes before the news left.
    watches.watch("github", URL, Some(snapshot("c", vec![])), watcher("c"));
    assert_eq!(watches.saved().len(), 1);
    assert_eq!(watches.leave("c", |url| url == URL).as_deref(), Some(URL));
    assert_eq!(watches.digest(URL).unwrap().recipients.len(), 2);
    assert_eq!(watches.leave("a", |url| url == URL).as_deref(), Some(URL));
    assert_eq!(watches.leave("a", |url| url == URL), None);
    assert_eq!(watches.leave("b", |_| true).as_deref(), Some(URL));
    assert_eq!(watches, Watches::default());
}
