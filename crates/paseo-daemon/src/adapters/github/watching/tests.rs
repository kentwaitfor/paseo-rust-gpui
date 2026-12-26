use std::path::Path;

use super::*;
use crate::adapters::files::TestFolder;
use crate::adapters::program::Launch;

const URL: &str = "https://github.com/owner/repo/pull/42";

/// A `gh` that gives these answers one after the other, and writes down what it was asked. A text that is no JSON is
/// what it says when it fails. It says yes to a question about the sign-in.
fn gh(folder: &TestFolder, answers: &[Value]) -> GitHub {
    let root = folder.0.to_str().unwrap();
    for (at, answer) in answers.iter().enumerate() {
        let (name, text) = match answer {
            Value::String(text) => ("failure", text.clone()),
            other => ("answer", other.to_string()),
        };
        std::fs::write(folder.0.join(format!("{name}-{at}")), text).unwrap();
    }
    let lines = format!(
        "cd '{root}'
case \"$*\" in *' user')
  echo \"$* $GH_TOKEN$GITHUB_TOKEN$GH_ENTERPRISE_TOKEN$GITHUB_ENTERPRISE_TOKEN\" >> signed-in
  [ ! -e signed-out ] || {{ echo 'HTTP 401: Bad credentials' >&2; exit 1; }}
  exit 0 ;;
esac
n=0
while [ -e question-$n ]; do n=$((n+1)); done
echo \"$GH_HOST $*\" > question-$n
[ ! -e failure-$n ] || {{ cat failure-$n >&2; exit 1; }}
cat answer-$n"
    );
    let script = folder.0.join("gh");
    std::fs::write(&script, lines).unwrap();
    let command = vec!["/bin/sh".to_owned(), script.to_str().unwrap().to_owned()];
    let variables = TOKENS.map(|name| (name.to_owned(), "secret".to_owned()));
    GitHub::new(Launch::new("gh", Some(command), variables.into()))
}

fn questions(folder: &TestFolder) -> Vec<String> {
    let files = (0..).map(|at| folder.0.join(format!("question-{at}")));
    let texts = files.map(|file| std::fs::read_to_string(file).ok());
    texts.take_while(Option::is_some).flatten().collect()
}

fn wanted(url: &str) -> AskedRequest {
    AskedRequest {
        url: url.into(),
        known: Map::new(),
        seen: HashSet::new(),
    }
}

fn page(nodes: &[Value]) -> Value {
    json!({ "nodes": nodes, "pageInfo": { "hasNextPage": false, "endCursor": null } })
}

fn page_before(cursor: &str, nodes: &[Value]) -> Value {
    json!({ "nodes": nodes, "pageInfo": { "hasNextPage": true, "endCursor": cursor } })
}

/// A pull request without anything but these.
fn request(others: Value) -> Value {
    let mut request = json!({
        "state": "OPEN",
        "headRefOid": "abc",
        "reviewDecision": null,
        "statusCheckRollup": null,
        "comments": page(&[]),
        "reviews": page(&[]),
        "reviewThreads": page(&[]),
        "timelineItems": { "nodes": [] },
    });
    let Value::Object(others) = others else {
        panic!("no object");
    };
    request.as_object_mut().unwrap().extend(others);
    json!({ "pullRequest": request })
}

fn answer(parts: &[Value]) -> Value {
    let mut data = Map::new();
    let limits = json!({ "limit": 5000, "remaining": 4900, "resetAt": "2100-01-01T00:00:00Z" });
    data.insert("rateLimit".into(), limits);
    for (at, part) in parts.iter().enumerate() {
        data.insert(format!("request{at}"), part.clone());
    }
    json!({ "data": data })
}

fn comment(id: &str, created: &str, updated: &str, edited: Option<&str>) -> Value {
    json!({
        "id": id,
        "url": format!("{URL}#{id}"),
        "createdAt": created,
        "updatedAt": updated,
        "lastEditedAt": edited,
    })
}

async fn look(github: &GitHub, asked: &AskedRequest) -> Result<Snapshot, String> {
    let looked = github.look("github.com", std::slice::from_ref(asked)).await;
    let first = looked.into_iter().next().unwrap();
    first.map_err(|failure| failure.to_string())
}

/// What is read from one answer.
async fn read_from(others: Value) -> Snapshot {
    let folder = TestFolder::new();
    let github = gh(&folder, &[answer(&[request(others)])]);
    look(&github, &wanted(URL)).await.unwrap()
}

/// The ids and times.
fn revisions(snapshot: &Snapshot) -> Vec<(&str, &str)> {
    let activity = snapshot.activity.iter();
    let activity = activity.map(|one| (&*one.id, one.updated_at.as_deref().unwrap_or_default()));
    activity.collect()
}

#[test]
fn an_address_is_always_written_in_the_same_way() {
    let github = GitHub::new(Launch::new("gh", None, Default::default()));
    for (address, expected) in [
        (
            "https://GitHub.com/Owner/Repo/pull/01?x=1#checks",
            "https://github.com/owner/repo/pull/1",
        ),
        (
            " https://github.com/owner/repo/pull/2/ ",
            "https://github.com/owner/repo/pull/2",
        ),
        (
            "HTTPS://ghe.example.com./a_b/c.d-e/PULL/3",
            "https://ghe.example.com/a_b/c.d-e/pull/3",
        ),
    ] {
        assert_eq!(github.url(address).as_deref(), Ok(expected), "{address}");
    }
    for address in [
        "",
        "é",
        "http://github.com/owner/repo/pull/1",
        "https://github.com/owner/repo/pull/1/files",
        "https://github.com/owner/repo/issues/1",
        "https://github.com/owner/../pull/1",
        "https://github.com/owner/repo/pull/0",
        "https://github.com/owner/repo/pull/2147483648",
        "https://github.com/owner/repo/pull/+1",
        "https://github.com/owner/repo/pull/1#a b",
        "https://user@github.com/owner/repo/pull/1",
    ] {
        assert_eq!(github.url(address), Err(NO_URL.into()), "{address}");
    }
    assert_eq!(github.describe(URL), "owner/repo #42");
    let company = github.describe("https://ghe.example.com/owner/repo/pull/3");
    assert_eq!(company, "ghe.example.com/owner/repo #3");
}

fn run(id: &str, name: &str, conclusion: &str, run: u64) -> Value {
    json!({
        "__typename": "CheckRun",
        "id": id,
        "name": name,
        "status": "COMPLETED",
        "conclusion": conclusion,
        "checkSuite": { "workflowRun": { "databaseId": run } },
    })
}

#[tokio::test]
async fn only_the_newest_run_of_a_check_counts() {
    let checks = async |state: &str, runs: &[Value]| {
        let rollup = json!({ "state": state, "contexts": page(runs) });
        let status = read_from(json!({ "statusCheckRollup": rollup }))
            .await
            .status;
        let each = status.checks.into_iter();
        let each: Vec<_> = each
            .map(|check| (check.id, check.state, check.url))
            .collect();
        (status.checks_state, each)
    };
    use CheckState::{Failed, Neutral, Passed, Pending};
    let one = |id: &str, state| (id.to_owned(), state, None);
    // GitHub's own word still counts the cancelled run.
    let runs = [
        run("plan-1", "plan", "CANCELLED", 1),
        run("plan-2", "plan", "SUCCESS", 2),
        run("build", "build", "SUCCESS", 1),
    ];
    let both = vec![one("plan-2", Passed), one("build", Passed)];
    assert_eq!(checks("FAILURE", &runs).await, (Passed, both));
    let runs = [
        run("lint", "lint", "CANCELLED", 1),
        run("build", "build", "SUCCESS", 1),
    ];
    let both = vec![one("lint", Failed), one("build", Passed)];
    assert_eq!(checks("FAILURE", &runs).await, (Failed, both));

    let status = |id: &str, state: &str, url: &str| {
        json!({
            "__typename": "StatusContext", "id": id, "context": id, "state": state, "targetUrl": url,
        })
    };
    let mut waiting = run("queued", "queued", "", 1);
    waiting["status"] = "QUEUED".into();
    waiting["conclusion"] = Value::Null;
    let runs = [
        status("ci", "SUCCESS", "https://example.com/ci"),
        status("other", "PENDING", "javascript:alert(1)"),
        run("skipped", "skipped", "SKIPPED", 1),
        waiting,
    ];
    let link = Some("https://example.com/ci".to_owned());
    let all = vec![
        ("ci".to_owned(), Passed, link),
        one("other", Pending),
        one("skipped", Neutral),
        one("queued", Pending),
    ];
    assert_eq!(checks("PENDING", &runs).await, (Pending, all));
}

#[tokio::test]
async fn leaving_the_merge_queue_is_news_except_for_a_merge() {
    let nodes = json!([
        { "id": "RFMQE_1", "reason": "failed_checks" },
        { "id": "RFMQE_2", "reason": "merged" },
        { "id": "RFMQE_3", "reason": null },
    ]);
    let read = read_from(json!({ "timelineItems": { "nodes": nodes } })).await;
    let removal = |id: &str, message: &str| Activity {
        id: id.into(),
        kind: ActivityKind::MergeQueueRemoval,
        url: URL.into(),
        updated_at: None,
        message: Some(message.into()),
    };
    assert_eq!(
        read.activity,
        [
            removal("RFMQE_1", "Removed from the merge queue (failed_checks)."),
            removal("RFMQE_3", "Removed from the merge queue."),
        ]
    );
}

#[tokio::test]
async fn older_comments_are_read_until_a_known_one() {
    let edited = comment("edited", "09", "12", Some("12"));
    let (known, older) = (
        comment("known", "11", "11", None),
        comment("older", "10", "10", None),
    );
    let folder = TestFolder::new();
    let first = request(json!({ "comments": page_before("more", &[older, known, edited]) }));
    let github = gh(&folder, &[answer(&[first])]);
    let known = json!({ "edited": "09", "known": "11", "older": "10" });
    let mut asked = wanted(URL);
    asked.known = known.as_object().unwrap().clone();
    let read = look(&github, &asked).await.unwrap();
    assert_eq!(
        revisions(&read),
        [("older", "10"), ("known", "11"), ("edited", "12")]
    );
    let questions = questions(&folder);
    assert_eq!(questions.len(), 1);
    let order = "comments(last: 100, orderBy: { field: UPDATED_AT, direction: ASC })";
    assert!(questions[0].contains(order));
    assert!(questions[0].contains("nodes { id url createdAt updatedAt lastEditedAt }"));

    // On the first page, everything was changed since. The next one has what is known.
    let folder = TestFolder::new();
    let recent = comment("recent", "10", "12", Some("12"));
    let first = request(json!({ "comments": page_before("page-2", &[recent]) }));
    let second = [
        comment("oldest", "07", "07", None),
        comment("old", "08", "08", None),
        comment("changed", "09", "11", Some("11")),
    ];
    let second = json!({ "pullRequest": { "comments": page_before("page-3", &second) } });
    let github = gh(&folder, &[answer(&[first]), answer(&[second])]);
    let known = json!({ "oldest": "07", "old": "08", "changed": "09", "recent": "10" });
    asked.known = known.as_object().unwrap().clone();
    let read = look(&github, &asked).await.unwrap();
    let all = [
        ("recent", "12"),
        ("oldest", "07"),
        ("old", "08"),
        ("changed", "11"),
    ];
    assert_eq!(revisions(&read), all);
    let questions = self::questions(&folder);
    assert_eq!(questions.len(), 2);
    assert!(questions[1].contains(r#"before: "page-2""#));
}

#[tokio::test]
async fn only_an_edit_is_a_new_revision() {
    // GitHub also counts other things as updates.
    let bumped = comment("comment", "09", "10", None);
    let review = |at: Option<&str>, edited: Option<&str>| {
        json!({
            "id": "review", "url": "r", "submittedAt": at, "updatedAt": "10", "lastEditedAt": edited,
        })
    };
    let inline = |edited: Option<&str>| {
        json!({
            "id": "inline", "url": "i", "publishedAt": "09", "updatedAt": "10", "lastEditedAt": edited,
        })
    };
    let all = async |comment: Value, review: Value, inline: Value| {
        let thread = json!({ "id": "thread", "comments": page(&[inline]) });
        read_from(json!({
            "comments": page(&[comment]),
            "reviews": page(&[review]),
            "reviewThreads": page(&[thread]),
        }))
        .await
    };
    let read = all(bumped, review(Some("09"), None), inline(None)).await;
    let kinds: Vec<_> = read.activity.iter().map(|one| one.kind).collect();
    use ActivityKind::{Comment, InlineComment, Review};
    assert_eq!(kinds, [Comment, Review, InlineComment]);
    assert_eq!(
        revisions(&read),
        [("comment", "09"), ("review", "09"), ("inline", "09")]
    );
    let edited = comment("comment", "09", "13", Some("13"));
    let read = all(edited, review(Some("09"), Some("13")), inline(Some("13"))).await;
    assert_eq!(
        revisions(&read),
        [("comment", "13"), ("review", "13"), ("inline", "13")]
    );
    // Nobody else can see a review before it is sent.
    let read = all(
        comment("comment", "09", "09", None),
        review(None, None),
        inline(None),
    )
    .await;
    assert_eq!(revisions(&read), [("comment", "09"), ("inline", "09")]);
}

#[tokio::test]
async fn one_question_asks_for_pages_of_many_pull_requests() {
    let folder = TestFolder::new();
    let first = request(json!({
        "comments": page_before("page-2", &[]),
        "reviewThreads": page(&[json!({
            "id": "a \"thread\"", "comments": page_before("inline-2", &[]),
        })]),
    }));
    let mut partly = answer(&[first, Value::Null, request(json!({ "state": "MERGED" }))]);
    partly["errors"] = json!([{ "path": ["request1", "pullRequest"], "message": "gone" }]);
    let comments =
        json!({ "pullRequest": { "comments": page(&[comment("old", "01", "01", None)]) } });
    let inline = json!({ "id": "inline", "url": "i", "publishedAt": "02", "lastEditedAt": null });
    let inline = json!({ "comments": page(&[inline]) });
    let github = gh(&folder, &[partly, answer(&[comments, inline])]);
    let urls = [1, 2, 3].map(|at| format!("https://github.com/owner/repo/pull/{at}"));
    let asked = urls.each_ref().map(|url| wanted(url));
    let read = github.look("github.com", &asked).await;
    let first = read[0].as_ref().unwrap();
    assert_eq!(revisions(first), [("old", "01"), ("inline", "02")]);
    let failed = read[1].as_ref().unwrap_err().to_string();
    assert_eq!(failed, format!("Could not read {}.", urls[1]));
    assert_eq!(read[2].as_ref().unwrap().status.state, State::Merged);
    let questions = questions(&folder);
    assert_eq!(questions.len(), 2);
    assert!(questions[0].contains("query PaseoWatchedChangeRequests {"));
    for number in 1..=3 {
        assert!(questions[0].contains(&format!("pullRequest(number: {number})")));
    }
    assert!(questions[1].contains(r#"node(id: "a \"thread\"")"#));
    assert!(questions[1].contains(r#"after: "inline-2""#));
}

#[tokio::test]
async fn pages_that_do_not_fit_together_are_no_answer() {
    let failed = Err(format!("Could not read {URL}."));
    let rollup = |state: &str, contexts: Value| json!({ "state": state, "contexts": contexts });
    let first = || {
        let contexts = page_before("checks-2", &[run("a", "a", "SUCCESS", 1)]);
        request(json!({ "statusCheckRollup": rollup("SUCCESS", contexts) }))
    };
    let second = |commit: &str, state: &str| {
        let contexts = page(&[run("b", "b", "SUCCESS", 1)]);
        json!({ "pullRequest": { "headRefOid": commit, "statusCheckRollup": rollup(state, contexts) } })
    };
    for (commit, state, is_right) in [
        ("abc", "SUCCESS", true),
        ("abc", "PENDING", false),
        ("def", "SUCCESS", false),
    ] {
        let folder = TestFolder::new();
        let answers = [answer(&[first()]), answer(&[second(commit, state)])];
        let read = look(&gh(&folder, &answers), &wanted(URL)).await;
        match is_right {
            true => assert_eq!(read.unwrap().status.checks.len(), 2),
            false => assert_eq!(read, failed),
        }
    }

    // GitHub leads in a circle, or nowhere.
    let again = json!({ "pullRequest": { "comments": page_before("same", &[]) } });
    let folder = TestFolder::new();
    let first = request(json!({ "comments": page_before("same", &[]) }));
    let github = gh(&folder, &[answer(&[first]), answer(&[again])]);
    assert_eq!(look(&github, &wanted(URL)).await, failed);
    let folder = TestFolder::new();
    let nowhere = request(json!({ "comments": page_before("", &[]) }));
    let github = gh(&folder, &[answer(&[nowhere])]);
    assert_eq!(look(&github, &wanted(URL)).await, failed);
}

#[tokio::test]
async fn a_host_that_allows_little_more_is_left_alone() {
    let folder = TestFolder::new();
    let mut last = answer(&[request(json!({}))]);
    last["data"]["rateLimit"]["remaining"] = 1.into();
    let github = gh(&folder, &[last]);
    assert!(github.pause("github.com").is_none());
    look(&github, &wanted(URL)).await.unwrap();
    let pause = github.pause("github.com").unwrap();
    let why = "GitHub GraphQL polling paused until 2100-01-01T00:00:01.000Z";
    assert_eq!(pause.why, why);
    assert!(github.pause("ghe.example.com").is_none());
    let refused = look(&github, &wanted(URL)).await;
    assert_eq!(refused, Err(format!("Could not read {URL}. {why}")));
    assert_eq!(questions(&folder).len(), 1);
}

#[tokio::test]
async fn a_failure_says_why() {
    let folder = TestFolder::new();
    let github = gh(&folder, &["no route to host".into()]);
    let failed = look(&github, &wanted(URL)).await.unwrap_err();
    let why = format!("Could not read {URL}. GitHub CLI command failed: gh api graphql ");
    assert!(failed.starts_with(&why), "{failed}");
}

#[tokio::test]
async fn a_company_host_needs_a_sign_in_of_its_own() {
    let url = "https://ghe.example.com/owner/repo/pull/42";
    let folder = TestFolder::new();
    let mut unlimited = answer(&[request(json!({}))]);
    unlimited["data"]["rateLimit"] = Value::Null;
    let github = gh(&folder, &[unlimited.clone(), unlimited]);
    let file = |name: &str| folder.0.join(name);
    std::fs::write(file("signed-out"), "").unwrap();
    let asked = [wanted(url)];
    let refused = github.look("ghe.example.com", &asked).await;
    let refused = refused[0].as_ref().unwrap_err().to_string();
    assert_eq!(refused, "GitHub CLI authentication failed");
    assert!(questions(&folder).is_empty());

    std::fs::remove_file(file("signed-out")).unwrap();
    for _ in 0..2 {
        let read = github.look("ghe.example.com", &asked).await;
        assert_eq!(read[0].as_ref().unwrap().status.head_sha, "abc");
    }
    // Once it worked, nobody asks again. The user's tokens for other hosts stay out of it.
    let signed_in = |file: &Path| std::fs::read_to_string(file).unwrap();
    let line = "api --hostname ghe.example.com --silent user \n";
    assert_eq!(signed_in(&file("signed-in")), line.repeat(2));
    assert!(questions(&folder)[0].contains("ghe.example.com"));
}
