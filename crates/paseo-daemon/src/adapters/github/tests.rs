use paseo_core::pull_requests::{Facts, Search};
use paseo_core::remotes::Address;
use serde_json::{Value, json};

use super::*;
use crate::adapters::files::TestFolder;

/// A `gh` that runs these lines of a shell script. The shell only reads the file. Starting it could fail while another
/// test starts a program at the same moment, because that has the file open for writing until then.
fn gh(folder: &TestFolder, lines: &str) -> GitHub {
    let script = folder.0.join("gh");
    std::fs::write(&script, lines).unwrap();
    let command = vec!["/bin/sh".to_owned(), script.to_str().unwrap().to_owned()];
    GitHub::new(Launch::new("gh", Some(command), Default::default()))
}

#[tokio::test]
async fn a_host_is_a_github_only_with_a_sign_in_that_works() {
    let cases = [
        ("exit 0", Some(true)),
        (
            "[ $1 = auth ] && { echo 'no oauth token found' >&2; exit 1; }",
            Some(false),
        ),
        // An old one that cannot say whether it has a token.
        (
            "[ $1 = auth ] && { echo 'unknown command \"token\"' >&2; exit 1; }; exit 0",
            Some(true),
        ),
        (
            "[ $1 = auth ] || { echo 'HTTP 401: Bad credentials' >&2; exit 1; }",
            Some(false),
        ),
        (
            "[ $1 = auth ] || { echo 'no route to host' >&2; exit 1; }",
            None,
        ),
    ];
    for (lines, expected) in cases {
        let folder = TestFolder::new();
        let found = gh(&folder, lines).is_on("git.example.com").await;
        assert_eq!(found.ok(), expected, "{lines}");
    }
}

#[tokio::test]
async fn a_sign_in_is_not_checked_every_time() {
    let folder = TestFolder::new();
    let place = Place {
        kind: HostKind::GitHub,
        folder: folder.0.to_str().unwrap().into(),
        host: None,
        origin: None,
    };
    let github = gh(&folder, "echo asked >> asked");
    for again in [false, false, true] {
        github.sign_in(&place, again).await.unwrap();
    }
    let asked = std::fs::read_to_string(folder.0.join("asked")).unwrap();
    assert_eq!(asked.lines().count(), 2);
}

fn wanted(folder: &TestFolder, branch: &str) -> Wanted {
    Wanted {
        place: Place {
            kind: HostKind::GitHub,
            folder: folder.0.to_str().unwrap().into(),
            host: None,
            origin: Address::read("https://github.com/team/app.git"),
        },
        search: Search {
            branch: branch.into(),
            owner: None,
            commit: None,
            local: branch.into(),
        },
    }
}

fn request(number: u64, branch: &str, state: &str) -> Value {
    json!({
        "number": number,
        "url": format!("https://github.com/team/app/pull/{number}"),
        "title": "Work",
        "state": state,
        "headRefName": branch,
        "headRefOid": "c1",
        "headRepositoryOwner": { "login": "team" },
        "mergeStateStatus": "CLEAN",
    })
}

/// A script that answers both questions about many pull requests, and writes down which one it was.
fn answers(requests: &Value, checks: &Value) -> String {
    let limits = json!({ "limit": 5000, "remaining": 4000, "resetAt": "2100-01-01T00:00:00Z" });
    let mut parts = (requests.clone(), checks.clone());
    parts.0["rateLimit"] = limits.clone();
    parts.1["rateLimit"] = limits;
    let (requests, checks) = (json!({ "data": parts.0 }), json!({ "data": parts.1 }));
    format!(
        "case \"$*\" in\n*PullRequestStatus*) echo requests >> asked; echo '{requests}' ;;\n*PullRequestChecks*) echo checks >> asked; echo '{checks}' ;;\nesac"
    )
}

fn repository(requests: &[Value]) -> Value {
    json!({
        "owner": { "login": "Team" },
        "defaultBranchRef": { "name": "main" },
        "squashMergeAllowed": true,
        "pullRequests": { "nodes": requests },
    })
}

fn checks(result: &str) -> Value {
    let run =
        json!({ "__typename": "CheckRun", "name": "b", "status": result, "conclusion": "SUCCESS" });
    let commit = json!({ "statusCheckRollup": { "contexts": { "nodes": [run] } } });
    json!({ "pullRequest": { "commits": { "nodes": [{ "commit": commit }] } } })
}

fn asked(folder: &TestFolder) -> Vec<String> {
    let asked = std::fs::read_to_string(folder.0.join("asked")).unwrap();
    asked.lines().map(str::to_owned).collect()
}

#[tokio::test]
async fn one_question_is_about_many_pull_requests() {
    let folder = TestFolder::new();
    let lines = answers(
        &json!({
            "t0": repository(&[request(1, "one", "OPEN")]),
            "t1": repository(&[]),
            "t3": repository(&[request(4, "main", "MERGED")]),
        }),
        &json!({ "t0": checks("IN_PROGRESS") }),
    );
    let branches = ["one", "two", "three", "main"].map(|branch| wanted(&folder, branch));
    let found = gh(&folder, &lines).pull_requests(&branches).await;
    assert_eq!(asked(&folder), ["requests", "checks"]);
    assert_eq!(found.pause, None);
    let first = found.each[0].as_ref().unwrap().as_ref().unwrap();
    assert!(first.has_running_checks());
    let Some(Facts::GitHub(facts)) = &first.facts else {
        panic!("no facts");
    };
    assert!(facts.rules.squash);
    assert_eq!(facts.merge_state.as_deref(), Some("CLEAN"));
    assert_eq!(found.each[1].as_ref().unwrap(), &None);
    assert!(found.each[2].is_err(), "GitHub left it out");
    // On the main branch, only an open one counts.
    assert_eq!(found.each[3].as_ref().unwrap(), &None);
}

#[tokio::test]
async fn the_checks_of_a_closed_pull_request_are_read_once() {
    let folder = TestFolder::new();
    let lines = answers(
        &json!({ "t0": repository(&[request(1, "one", "CLOSED")]) }),
        &json!({ "t0": checks("COMPLETED") }),
    );
    let github = gh(&folder, &lines);
    for _ in 0..2 {
        let found = github.pull_requests(&[wanted(&folder, "one")]).await;
        assert_eq!(
            found.each[0]
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .checks
                .len(),
            1
        );
    }
    assert_eq!(asked(&folder), ["requests", "checks", "requests"]);
}

#[tokio::test]
async fn a_host_that_refuses_more_questions_is_left_alone_until_it_allows_them() {
    let folder = TestFolder::new();
    let lines = "case \"$*\" in
*rate_limit*) echo '{\"resources\":{\"graphql\":{\"remaining\":0,\"reset\":4102444800}}}' ;;
*) echo 'GraphQL: API rate limit exceeded' >&2; exit 1 ;;
esac";
    let found = gh(&folder, lines)
        .pull_requests(&[wanted(&folder, "one")])
        .await;
    let until = "2100-01-01T00:00:01Z".parse().unwrap();
    assert_eq!(found.pause, Some(until));
    assert!(matches!(found.each[0], Err(Failure::Paused(at)) if at == until));
}
