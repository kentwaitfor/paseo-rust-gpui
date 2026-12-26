//! Uses the panel as a person would, without a window, a daemon or a code host.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Bounds, Context, Entity, Pixels, Size, point, px, size};
use paseo_git_actions::Forge;
use paseo_protocol::CheckoutCheckDetails;
use paseo_pull_request::{CheckKey, ForChat, ForChatKind, PullRequest};
use paseo_pull_request_view::names::{
    self, actions, card, check, check_for_chat, for_chat, header,
};
use paseo_pull_request_view::{Jobs, Panel, PanelEvent, Shown, Told};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::Preference;
use serde_json::{Value, json};

/// As large as the panel is beside a chat, and in a phone.
const WINDOW: Size<Pixels> = size(px(320.), px(864.));
const PHONE: Size<Pixels> = size(px(390.), px(800.));

const HOUR: u64 = 3_600_000;
const NOW: u64 = 100 * 24 * HOUR;

fn web(path: &str) -> String {
    format!("https://example.com/acme/app/{path}")
}

fn written(kind: &str, id: &str, author: &str, body: &str, more: &Value) -> Value {
    let mut message = json!({
        "kind": kind, "id": id, "author": author, "authorUrl": null, "avatarUrl": null,
        "body": body, "createdAt": NOW - 2 * HOUR, "url": web(id),
    });
    let more = more.as_object().expect("fields").clone();
    message.as_object_mut().expect("fields").extend(more);
    message
}

fn at(thread: &str, path: &str, is_resolved: bool) -> Value {
    json!({"location": {"threadId": thread, "path": path, "line": 7, "isResolved": is_resolved}})
}

/// A comment, a review with two threads of which one is done, a thread about everything, and a
/// review without a word.
fn messages() -> Vec<Value> {
    let in_review = |id, path, is_resolved| {
        let mut more = at(id, path, is_resolved);
        more["reviewId"] = json!("r1");
        more
    };
    let refused = json!({"reviewState": "changes_requested"});
    let open = in_review("t1", "src/place.rs", false);
    vec![
        written(
            "comment",
            "c1",
            "ann",
            "See [this](https://example.com/page).",
            &json!({}),
        ),
        written("review", "r1", "bob", "Two things.", &refused),
        written("comment", "c2", "bob", "What if it is empty?", &open),
        written(
            "comment",
            "c3",
            "ann",
            "Then nothing moves.",
            &at("t1", "src/place.rs", false),
        ),
        written(
            "comment",
            "c4",
            "bob",
            "Name it.",
            &in_review("t2", "src/main.rs", true),
        ),
        written(
            "comment",
            "c5",
            "carla",
            "And the phone?",
            &json!({"threadId": "d1"}),
        ),
        written(
            "review",
            "r2",
            "carla",
            "",
            &json!({"reviewState": "approved"}),
        ),
    ]
}

fn checks() -> Value {
    json!([
        {"name": "build", "status": "success", "url": web("build"), "checkRunId": 1},
        {"name": "test", "status": "failure", "url": web("test"), "checkRunId": 3},
        {"name": "lint", "status": "failure", "url": "file:///etc/hosts"},
        {"name": "docs", "status": "skipped", "url": web("docs"), "checkRunId": 5},
    ])
}

fn status() -> Value {
    json!({
        "number": 128, "url": web("pull/128"), "title": "Keep the place", "state": "open",
        "baseRefName": "main", "headRefName": "feature", "isMerged": false, "isDraft": false,
        "mergeable": "MERGEABLE", "checks": checks(), "checksStatus": "failure",
        "reviewDecision": null, "repoOwner": "acme", "repoName": "app", "forgeSpecific": null,
    })
}

fn request(forge: &str, mut status: Value, messages: Vec<Value>) -> Arc<PullRequest> {
    status["forge"] = json!(forge);
    let status = serde_json::from_value(status).expect("a pull request");
    let messages = Value::Array(messages);
    let messages: Vec<_> = serde_json::from_value(messages).expect("messages");
    let request = PullRequest::read(Forge::new(Some(forge)), &status, &messages, NOW as f64);
    Arc::new(request.expect("it has a number"))
}

fn told(request: Arc<PullRequest>) -> Told {
    Told {
        shown: Shown::Request {
            request,
            waits_for_messages: false,
        },
        refreshes: Some(false),
        jobs: None,
        takes_chat: true,
        explains_checks: true,
    }
}

fn open_request() -> Told {
    told(request("github", status(), messages()))
}

struct Person {
    driver: Driver,
    panel: Entity<Panel>,
    heard: Rc<RefCell<Vec<PanelEvent>>>,
}

impl Person {
    fn sees(told: Told) -> Self {
        Self::uses(WINDOW, Pointer::Mouse, told)
    }

    fn uses(window: Size<Pixels>, pointer: Pointer, told: Told) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(vec![]));
        let (out, events) = (made.clone(), heard.clone());
        let driver = Driver::open(window, Preference::Auto, move |window, cx| {
            cx.set_global(pointer);
            let me = cx.entity();
            let hear = move |_: &mut Panel, _, event: &PanelEvent, _: &mut Context<Panel>| {
                events.borrow_mut().push(event.clone());
            };
            cx.subscribe(&me, hear).detach();
            out.replace(Some(me));
            Panel::new(window, cx)
        });
        let panel = made.take().expect("it was made");
        let mut person = Self {
            driver,
            panel,
            heard,
        };
        person.told(told);
        person
    }

    fn told(&mut self, told: Told) {
        self.change(|panel, cx| panel.tell(told, cx));
    }

    fn change<R>(&mut self, change: impl FnOnce(&mut Panel, &mut Context<Panel>) -> R) -> R {
        let panel = self.panel.clone();
        let made = self.driver.update(|_, cx| panel.update(cx, change));
        self.driver.wait(Duration::from_millis(20));
        made
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(20));
    }

    fn sees_it(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn place(&mut self, name: &Name) -> Bounds<Pixels> {
        let place = self.driver.find(name);
        place.unwrap_or_else(|| panic!("there is no {}", name.as_str()))
    }

    fn label(&mut self, name: &Name) -> String {
        let heard = self.driver.heard(name);
        let label = heard.and_then(|heard| heard.label);
        label.unwrap_or_else(|| panic!("nothing is said about {}", name.as_str()))
    }

    /// Everything since the last time.
    fn heard(&mut self) -> Vec<PanelEvent> {
        self.heard.take()
    }

    /// The titles of what went to the agent since the last time.
    fn added(&mut self) -> Vec<ForChat> {
        let events = self.heard().into_iter();
        let parts = events.map(|event| match event {
            PanelEvent::Add(parts) => parts,
            other => panic!("nothing else was wanted: {other:?}"),
        });
        parts.flatten().collect()
    }
}

fn titles(parts: &[ForChat]) -> Vec<&str> {
    parts.iter().map(|part| part.title.as_str()).collect()
}

fn opened(url: &str) -> Vec<PanelEvent> {
    vec![PanelEvent::Open(url.into())]
}

#[test]
fn it_says_what_the_pull_request_is_and_leads_to_it() {
    let mut person = Person::sees(open_request());
    assert_eq!(person.label(&names::TITLE), "Keep the place #128");
    assert_eq!(person.label(&names::STATE), "Open");
    for name in [names::TITLE, names::VIEW] {
        person.click(&name);
        assert_eq!(person.heard(), opened(&web("pull/128")));
    }
    for (change, label) in [
        (json!({"isDraft": true}), "Draft"),
        (json!({"isMerged": true, "state": "merged"}), "Merged"),
        (json!({"state": "closed"}), "Closed"),
    ] {
        let mut status = status();
        let change = change.as_object().expect("fields").clone();
        status.as_object_mut().expect("fields").extend(change);
        person.told(told(request("github", status, vec![])));
        assert_eq!(person.label(&names::STATE), label);
    }
}

#[test]
fn it_reads_everything_again_once_at_a_time() {
    let mut person = Person::sees(open_request());
    let label = person.label(&names::REFRESH);
    assert_eq!(label, "Refresh git and GitHub state");
    person.click(&names::REFRESH);
    assert_eq!(person.heard(), [PanelEvent::Refresh]);
    person.told(Told {
        refreshes: Some(true),
        ..open_request()
    });
    assert!(person.sees_it(&names::REFRESHING));
    person.click(&names::REFRESH);
    assert_eq!(person.heard(), []);
    // An older daemon can't.
    person.told(Told {
        refreshes: None,
        ..open_request()
    });
    assert!(!person.sees_it(&names::REFRESH));
}

#[test]
fn checks_are_in_groups_that_fold() {
    let mut person = Person::sees(open_request());
    let summary = person.label(&names::CHECK_SUMMARY);
    let counts = "2 failing, 1 successful, 1 skipped checks";
    assert_eq!(
        summary,
        format!("Some checks were not successful. {counts}")
    );
    let failing = names::group(paseo_pull_request::Kind::Failure);
    assert_eq!(person.label(&failing), "2 failing checks");
    person.click(&failing);
    assert!(!person.sees_it(&check("failure-0")));
    assert!(person.sees_it(&check("success-0")));
    person.click(&failing);
    assert!(person.sees_it(&check("failure-0")));

    person.click(&names::CHECK_SUMMARY);
    assert!(!person.sees_it(&failing));
    assert!(!person.change(|panel, _| panel.shows_checks()));
    person.click(&names::CHECK_SUMMARY);
    assert!(person.sees_it(&failing));
    let shows = PanelEvent::ShowsChecks;
    assert_eq!(person.heard(), [shows(false), shows(true)]);
}

#[test]
fn a_check_leads_only_to_the_web() {
    let mut person = Person::sees(open_request());
    person.click(&check("failure-0"));
    assert_eq!(person.heard(), opened(&web("test")));
    person.click(&check("failure-1"));
    assert_eq!(person.heard(), []);
}

#[test]
fn a_failed_check_goes_to_the_agent_with_what_is_known_about_it() {
    let mut person = Person::sees(open_request());
    let button = check_for_chat("failure-0");
    // What went well is of no use there.
    assert!(!person.sees_it(&check_for_chat("success-0")));
    person.click(&button);
    let asked = person.heard();
    assert!(matches!(&asked[..], [PanelEvent::Explain(check)] if check.name == "test"));
    assert_eq!(person.label(&button), "Adding...");
    person.click(&button);
    assert_eq!(person.heard(), []);

    let details = json!({"checkRunId": 3, "name": "test", "conclusion": "timed_out"});
    let details: CheckoutCheckDetails = serde_json::from_value(details).expect("details");
    person.change(|panel, cx| panel.explain(&CheckKey::Run(3), Some(&details), cx));
    let added = person.added();
    assert_eq!(titles(&added), ["test"]);
    assert_eq!(added[0].kind, ForChatKind::Check);
    assert!(added[0].text.contains("Conclusion: timed_out"));
    assert_eq!(person.label(&button), "Add to chat");
    // A second answer changes nothing.
    person.change(|panel, cx| panel.explain(&CheckKey::Run(3), Some(&details), cx));
    assert_eq!(person.heard(), []);
}

#[test]
fn a_check_without_more_to_know_goes_to_the_agent_at_once() {
    let mut person = Person::sees(open_request());
    person.click(&check_for_chat("failure-1"));
    assert_eq!(titles(&person.added()), ["lint"]);
    person.told(Told {
        explains_checks: false,
        ..open_request()
    });
    person.click(&check_for_chat("failure-0"));
    assert_eq!(titles(&person.added()), ["test"]);
    person.told(Told {
        takes_chat: false,
        ..open_request()
    });
    for name in [check_for_chat("failure-0"), names::ADD_ALL, for_chat("c1")] {
        assert!(!person.sees_it(&name), "{} needs an agent", name.as_str());
    }
}

#[test]
fn messages_fold_and_what_is_resolved_is_folded_already() {
    let mut person = Person::sees(open_request());
    let folded = person.place(&header("thread:t2")).size.height + px(2.);
    let unfolded = person.place(&card("c1")).size.height;
    assert!(unfolded > folded);
    assert!(person.sees_it(&for_chat("thread:t1")));
    assert!(!person.sees_it(&for_chat("thread:t2")));
    person.click(&header("c1"));
    assert!(person.place(&card("c1")).size.height < unfolded);
    assert!(!person.sees_it(&for_chat("c1")));
    // It stays so when something new comes.
    let mut more = messages();
    more.push(written("comment", "c9", "dan", "Late.", &json!({})));
    person.told(told(request("github", status(), more)));
    assert!(!person.sees_it(&for_chat("c1")));
    person.click(&header("c1"));
    assert_eq!(person.place(&card("c1")).size.height, unfolded);

    person.driver.resize(size(px(320.), px(3000.)));
    person.click(&header("thread:t2"));
    assert!(person.sees_it(&for_chat("thread:t2")));
    // A folded review keeps its button, but hides its threads.
    person.click(&header("r1"));
    assert!(person.sees_it(&for_chat("r1")));
    assert!(!person.sees_it(&header("thread:t1")));
}

#[test]
fn a_review_without_a_word_leads_to_the_web() {
    let mut person = Person::uses(size(px(320.), px(3000.)), Pointer::Mouse, open_request());
    person.click(&header("r2"));
    assert_eq!(person.heard(), opened(&web("r2")));
}

#[test]
fn messages_go_to_the_agent_one_by_one_or_all() {
    let mut person = Person::uses(size(px(320.), px(3000.)), Pointer::Mouse, open_request());
    for (id, title) in [
        ("c1", "ann"),
        ("r1", "bob"),
        ("thread:t1", "src/place.rs:7"),
        ("thread:d1", "Discussion thread"),
    ] {
        person.click(&for_chat(id));
        assert_eq!(titles(&person.added()), [title]);
        assert!(person.sees_it(&for_chat(id)), "it is still unfolded");
    }
    person.click(&names::ADD_ALL);
    let all = person.added();
    // Not the thread that is done, nor the review without a word.
    let expected = ["ann", "bob", "src/place.rs:7", "Discussion thread"];
    assert_eq!(titles(&all)[..4], expected);
    assert!(!all.iter().any(|part| part.title.starts_with("src/main.rs")));
}

#[test]
fn a_menu_offers_what_can_be_done_with_a_message() {
    let mut person = Person::uses(size(px(320.), px(3000.)), Pointer::Mouse, open_request());
    let choose = |person: &mut Person, id: &str, choice: &Name| {
        person.click(&actions(id));
        person.driver.wait(Duration::from_millis(500));
        person.click(choice);
        person.driver.wait(Duration::from_millis(500));
    };
    choose(&mut person, "c1", &names::MENU_CHAT);
    assert_eq!(titles(&person.added()), ["ann"]);
    choose(&mut person, "c1", &names::MENU_COPY);
    let copied = person.driver.update(|_, cx| cx.read_from_clipboard());
    let copied = copied.and_then(|item| item.text());
    assert_eq!(
        copied.as_deref(),
        Some("See [this](https://example.com/page).")
    );
    choose(&mut person, "c1", &names::MENU_OPEN);
    assert_eq!(person.heard(), opened(&web("c1")));
    // The menu did not fold it.
    assert!(person.sees_it(&for_chat("c1")));

    // There is nothing to copy of a whole thread.
    person.click(&actions("thread:t1"));
    person.driver.wait(Duration::from_millis(500));
    assert_eq!(person.label(&names::MENU_OPEN), "Open on GitHub");
    assert!(!person.sees_it(&names::MENU_COPY));
    assert!(!person.sees_it(&names::MENU_CHAT));
}

#[test]
fn the_edge_moves_but_never_below_the_checks() {
    let mut person = Person::sees(open_request());
    let before = person.place(&names::OVERVIEW).size.height;
    assert!(before <= WINDOW.height / 2.);
    person.driver.drag_down(&names::SEPARATOR, -100);
    person.driver.wait(Duration::from_millis(20));
    assert_eq!(
        person.place(&names::OVERVIEW).size.height,
        before - px(100.)
    );
    // Each part keeps a tenth.
    person.driver.drag_down(&names::SEPARATOR, -800);
    person.driver.wait(Duration::from_millis(20));
    let least = person.place(&names::OVERVIEW).size.height;
    assert!((least - WINDOW.height * 0.1).abs() < px(1.), "{least}");
    // It has nothing to fill more room with.
    person.driver.drag_down(&names::SEPARATOR, 800);
    person.driver.wait(Duration::from_millis(20));
    let content = person.place(&names::CHECKS).bottom() - person.place(&names::OVERVIEW).top();
    let most = person.place(&names::OVERVIEW).size.height;
    assert!((most - content).abs() < px(1.), "{most} of {content}");
}

#[test]
fn the_edge_shows_itself_under_a_resting_mouse() {
    let mut person = Person::sees(open_request());
    person.driver.hover(&names::SEPARATOR);
    assert!(!person.sees_it(&names::SEPARATOR_LINE));
    person.driver.wait(Duration::from_millis(160));
    person.driver.wait(Duration::from_millis(20));
    assert!(person.sees_it(&names::SEPARATOR_LINE));
    person.driver.move_mouse(point(px(100.), px(5.)));
    person.driver.wait(Duration::from_millis(20));
    assert!(!person.sees_it(&names::SEPARATOR_LINE));
}

#[test]
fn without_the_messages_there_is_no_edge() {
    let mut person = Person::sees(open_request());
    person.click(&names::ACTIVITY);
    assert!(!person.sees_it(&names::SEPARATOR));
    assert!(!person.sees_it(&names::TIMELINE));
    let header = person.place(&names::ACTIVITY);
    assert_eq!(header.bottom(), WINDOW.height, "it is at the very end");
    person.click(&names::ACTIVITY);
    assert!(person.sees_it(&names::SEPARATOR));
}

#[test]
fn a_finger_has_more_room() {
    let mut person = Person::uses(PHONE, Pointer::Finger, open_request());
    assert_eq!(person.place(&names::REFRESH).size, size(px(44.), px(44.)));
    assert_eq!(person.place(&names::SEPARATOR).size, size(px(88.), px(24.)));
    let before = person.place(&names::OVERVIEW).size.height;
    person.driver.drag_down(&names::SEPARATOR, -5);
    person.driver.wait(Duration::from_millis(20));
    assert_eq!(person.place(&names::OVERVIEW).size.height, before);
    person.driver.drag_down(&names::SEPARATOR, -60);
    person.driver.wait(Duration::from_millis(20));
    assert_eq!(person.place(&names::OVERVIEW).size.height, before - px(60.));
}

#[test]
fn a_pipeline_is_there_in_place_of_the_checks() {
    let mut status = status();
    status["forgeSpecific"] = json!({
        "forge": "gitlab", "approvalsRequired": 2, "approvalsGiven": 1, "pipelineId": 77,
        "pipelineStatus": "running", "pipelineUrl": web("pipelines/77"),
    });
    let request = request("gitlab", status, vec![]);
    let with = |jobs| Told {
        jobs,
        ..told(request.clone())
    };
    let mut person = Person::sees(with(Some(Jobs::Loading)));
    assert_eq!(person.label(&names::TITLE), "Keep the place !128");
    assert!(person.sees_it(&names::APPROVALS));
    assert!(!person.sees_it(&names::CHECKS));
    assert_eq!(person.label(&names::JOBS_SAY), "Loading pipeline…");
    person.told(with(Some(Jobs::Failed)));
    assert_eq!(
        person.label(&names::JOBS_SAY),
        "Could not load pipeline jobs"
    );
    person.told(with(Some(Jobs::Known(vec![]))));
    assert_eq!(person.label(&names::JOBS_SAY), "No jobs");

    let stages = json!([{"name": "test", "status": "running", "jobs": [
        {"id": 1, "name": "units", "stage": "test", "status": "running", "url": web("units")},
        {"id": 2, "name": "old", "stage": "test", "status": "failed", "url": null},
    ]}]);
    let stages = serde_json::from_value(stages).expect("stages");
    person.told(with(Some(Jobs::Known(stages))));
    assert!(!person.sees_it(&names::JOBS_SAY));
    assert!(person.sees_it(&names::job_count(paseo_pull_request::Kind::Failure)));
    person.click(&names::PIPELINE);
    assert_eq!(person.heard(), opened(&web("pipelines/77")));
    person.click(&names::job("0-0"));
    assert_eq!(person.heard(), opened(&web("units")));
    person.click(&names::job("0-1"));
    assert_eq!(person.heard(), []);
    person.click(&names::JOBS);
    assert!(!person.sees_it(&names::PIPELINE));
    assert_eq!(person.heard(), [PanelEvent::ShowsChecks(false)]);

    // An older daemon knows only the checks.
    person.told(with(None));
    assert!(person.sees_it(&names::CHECKS));
}

#[test]
fn it_says_so_while_there_is_nothing_to_show() {
    let of = |shown| Told {
        shown,
        ..Told::default()
    };
    let mut person = Person::sees(of(Shown::Nothing));
    assert_eq!(person.label(&names::EMPTY), "No pull request yet");
    person.told(of(Shown::Loading));
    assert_eq!(person.label(&names::LOADING), "Loading pull request");
    person.told(of(Shown::Failed));
    assert_eq!(person.label(&names::FAILED), "Failed to refresh git state.");
    person.click(&names::RETRY);
    assert_eq!(person.heard(), [PanelEvent::Refresh]);

    let quiet = request("github", status(), vec![]);
    person.told(told(quiet.clone()));
    assert_eq!(person.label(&names::NO_ACTIVITY), "No activity yet");
    assert!(!person.sees_it(&names::ADD_ALL));
    person.told(of(Shown::Request {
        request: quiet,
        waits_for_messages: true,
    }));
    assert!(person.sees_it(&names::ACTIVITY_LOADING));
    assert!(!person.sees_it(&names::NO_ACTIVITY));
}

#[test]
fn messages_of_older_daemons_without_ids_are_told_apart() {
    let mut all = vec![];
    for author in ["ann", "bob"] {
        let mut message = written("comment", "", author, "Same.", &json!({}));
        message.as_object_mut().expect("fields").remove("id");
        all.push(message);
    }
    let mut person = Person::sees(told(request("github", status(), all)));
    person.click(&header(""));
    assert!(!person.sees_it(&for_chat("")));
    assert!(person.sees_it(&for_chat("#2")));
}
