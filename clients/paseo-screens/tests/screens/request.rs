//! The pull request of a workspace, in the explorer.

use paseo_attachments_view::names as attached;
use paseo_changes_view::names as changes;
use paseo_client::checkouts::{Activity, Fetched, PullRequestStatus};
use paseo_protocol::CheckoutPrStatusResponsePayload;
use paseo_pull_request_view::names as request;
use paseo_screens::FromCheckout;
use paseo_workspaces::ExplorerView;

use super::explorer::{explorer_tab, sees_changes};
use super::*;

/// Of GitLab, with a pipeline in this state.
pub fn merge_request(number: i64, pipeline: &str) -> FromCheckout {
    let url = format!("https://git.example.com/a/b/-/merge_requests/{number}");
    let said: CheckoutPrStatusResponsePayload = from(json!({
        "cwd": "/repo", "requestId": "r", "error": null, "githubFeaturesEnabled": true,
        "authState": "authenticated", "forge": "gitlab", "status": {
            "number": number, "url": url, "title": "A change", "state": "open",
            "baseRefName": "main", "headRefName": "feature", "isMerged": false,
            "forgeSpecific": {
                "forge": "gitlab", "approvalsRequired": 0, "approvalsGiven": 0,
                "pipelineId": 42, "pipelineStatus": pipeline,
            },
        },
    }));
    FromCheckout::PullRequest(Fetched {
        value: Some(Arc::new(PullRequestStatus::from(&said))),
        ..Fetched::default()
    })
}

fn comment() -> FromCheckout {
    let activity = Arc::new(Activity {
        items: vec![from(json!({
            "kind": "comment", "id": "c1", "author": "octocat", "url": "https://example.com",
            "body": "Nice", "createdAt": 0,
        }))],
        ..Activity::default()
    });
    let fetched = Fetched {
        value: Some(activity.clone()),
        ..Fetched::default()
    };
    FromCheckout::Activity(fetched, Some(activity))
}

#[test]
fn a_pull_request_gets_a_tab_and_is_followed_there() {
    let mut app = sees_changes(&Rc::default());
    let tab = explorer_tab(ExplorerView::PullRequest);
    assert!(!app.is_there(&tab));
    app.show_checkout(merge_request(7, "success"));
    assert_eq!(app.label(&tab).as_deref(), Some("7"));
    assert!(app.of_explorer().is_empty(), "the changes stay in front");

    app.driver.click(&tab);
    let told = [
        "changes nothing",
        "no commits",
        "activity",
        "more about 42 in 7",
    ];
    assert_eq!(app.of_explorer(), told);
    app.show_checkout(comment());
    assert!(app.is_there(&request::card("c1")));
    app.driver.wait(Duration::from_secs(40));
    assert!(app.of_explorer().is_empty(), "the pipeline is over");

    app.driver.click(&request::REFRESH);
    assert_eq!(app.of_explorer(), ["Refresh"]);
    app.driver.click(&explorer_tab(ExplorerView::Files));
    assert!(app.of_explorer().contains(&"no activity".to_owned()));
}

#[test]
fn jobs_are_asked_for_again_while_the_pipeline_runs() {
    let mut app = sees_changes(&Rc::default());
    app.show_checkout(merge_request(7, "running"));
    app.driver.click(&explorer_tab(ExplorerView::PullRequest));
    app.of_explorer();
    let jobs = ["more about 42 in 7"];
    app.driver.wait(Duration::from_secs(16));
    assert_eq!(app.of_explorer(), jobs);
    app.driver.click(&request::JOBS);
    app.driver.wait(Duration::from_secs(40));
    assert!(app.of_explorer().is_empty(), "nobody sees them");
    app.driver.click(&request::JOBS);
    assert_eq!(app.of_explorer(), jobs);
    app.show_checkout(merge_request(8, "success"));
    assert_eq!(app.of_explorer(), ["more about 42 in 8"]);
}

#[test]
fn a_daemon_that_can_not_tell_the_jobs_is_asked_some_times() {
    let mut app = App::open(WIDE);
    app.asked.refuses.replace(Some("no".into()));
    app.tell_files(agents(), true);
    app.driver.click(&row("one"));
    app.show_checkout(merge_request(7, "success"));
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.driver.click(&explorer_tab(ExplorerView::PullRequest));
    app.of_explorer();
    let mut asked = 0;
    for _ in 0..60 {
        app.driver.wait(Duration::from_secs(1));
        asked += app.of_explorer().len();
    }
    assert_eq!(asked, 3);
    assert!(app.is_there(&request::JOBS_SAY));
}

#[test]
fn the_changes_lead_to_the_pull_request() {
    let mut app = sees_changes(&Rc::default());
    app.show_checkout(merge_request(7, "success"));
    app.driver.click(&changes::REQUEST);
    app.driver.wait(Duration::from_secs(1));
    assert!(app.is_there(&request::PANEL));
}

#[test]
fn the_command_center_opens_the_pull_request() {
    let mut app = sees_changes(&Rc::default());
    app.show_checkout(merge_request(7, "success"));
    crate::center::with(&mut app.driver, "k");
    app.driver.type_text("open pull");
    app.settle();
    let open = crate::center::entry("workspace:tab:open:pull-request");
    app.driver.click(&open);
    app.driver.wait(Duration::from_secs(1));
    assert!(app.is_there(&request::PANEL));
}

/// Of GitHub, with a check that failed.
fn with_check() -> FromCheckout {
    let url = "https://example.com/a/b/pull/7";
    let said: CheckoutPrStatusResponsePayload = from(json!({
        "cwd": "/repo", "requestId": "r", "error": null, "githubFeaturesEnabled": true,
        "authState": "authenticated", "forge": "github", "status": {
            "number": 7, "url": url, "title": "A change", "state": "open", "repoOwner": "a",
            "repoName": "b", "baseRefName": "main", "headRefName": "feature", "isMerged": false,
            "checks": [
                { "name": "test", "status": "failure", "url": url, "checkRunId": 5 },
            ],
        },
    }));
    FromCheckout::PullRequest(Fetched {
        value: Some(Arc::new(PullRequestStatus::from(&said))),
        ..Fetched::default()
    })
}

/// In the box of the shown chat.
fn is_attached(app: &mut App, key: &str) -> bool {
    app.is_there(&attached::remove("composer-a", key))
}

#[test]
fn parts_of_it_go_with_the_next_message() {
    let mut app = sees_changes(&Rc::default());
    app.load("a", Status::Ready, true);
    app.show_checkout(with_check());
    app.show_checkout(comment());
    app.driver.click(&explorer_tab(ExplorerView::PullRequest));
    app.asked.take();

    app.driver.click(&request::ADD_ALL);
    app.driver.click(&request::check_for_chat("failure-0"));
    assert!(app.asked.take().contains(&"more about 5 in 7".to_owned()));
    let (said, check) = ("comment:7:c1", "check:7:check-run:5");
    assert!(is_attached(&mut app, said));
    assert!(is_attached(&mut app, check));

    app.driver.click(&attached::remove("composer-a", check));
    assert!(!is_attached(&mut app, check));
    app.driver.click(&composer::TEXT);
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["send a:  + something"]);
    assert!(!is_attached(&mut app, said), "it is with the agent now");
}
