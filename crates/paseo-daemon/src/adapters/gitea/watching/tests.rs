use std::fmt::Write;

use serde_json::json;

use super::*;
use crate::adapters::files::TestFolder;
use crate::adapters::host_program::HostProgram;
use crate::adapters::program::Launch;

const ORIGIN: &str = "https://codeberg.org";
const URL: &str = "https://codeberg.org/org/repo/pulls/1";
const REQUEST: &str = "repos/org/repo/pulls/1";
const STATUSES: &str = "repos/org/repo/commits/abc/status?limit=50&page=1";
const TASKS: &str = "repos/org/repo/actions/tasks?limit=50&page=1";
const COMMENTS: &str = "repos/org/repo/issues/1/comments?page=1&limit=50";
const REVIEWS: &str = "repos/org/repo/pulls/1/reviews?page=1&limit=50";

/// A `tea` with one login and answers for each part of the API. It writes down what it was asked.
struct Tea {
    folder: TestFolder,
    gitea: Gitea,
}

impl Tea {
    /// A pull request without anything.
    fn new() -> Self {
        let folder = TestFolder::new();
        let root = folder.0.to_str().unwrap();
        let lines = format!(
            "cd '{root}'
echo \"$*\" >> asked
[ $1 != login ] || {{ cat logins; exit 0; }}
for path; do :; done
file=$(echo \"$path\" | tr '/' '|')
[ -e \"$file\" ] || {{ echo \"no answer to $path\" >&2; exit 1; }}
[ ! -e \"$file head\" ] || cat \"$file head\" >&2
cat \"$file\""
        );
        let script = folder.0.join("tea");
        std::fs::write(&script, lines).unwrap();
        let command = vec!["/bin/sh".to_owned(), script.to_str().unwrap().to_owned()];
        let usual = Gitea::default();
        let gitea = Gitea {
            program: HostProgram {
                launch: Launch::new("tea", Some(command), Default::default()),
                ..usual.program
            },
            ..usual
        };
        let tea = Self { folder, gitea };
        tea.logins(json!([{ "name": "cb", "url": ORIGIN }]));
        tea.request(json!({}));
        tea.statuses(json!([]));
        tea.tasks(json!([]));
        tea.answer(COMMENTS, json!([]));
        tea.answer(REVIEWS, json!([]));
        tea
    }

    fn logins(&self, all: Value) {
        std::fs::write(self.folder.0.join("logins"), all.to_string()).unwrap();
    }

    fn file(&self, path: &str) -> std::path::PathBuf {
        self.folder.0.join(path.replace('/', "|"))
    }

    fn says(&self, path: &str, status: &str, headers: &[&str], body: Value) {
        let mut text = format!("HTTP/2.0 {status}\r\n");
        for header in headers {
            write!(text, "{header}\r\n").unwrap();
        }
        write!(text, "\r\n{body}").unwrap();
        std::fs::write(self.file(path), text).unwrap();
    }

    fn answer(&self, path: &str, body: Value) {
        self.says(path, "200 OK", &[], body);
    }

    fn request(&self, more: Value) {
        self.answer(REQUEST, request(more));
    }

    fn statuses(&self, all: Value) {
        self.answer(STATUSES, json!({ "statuses": all }));
    }

    fn tasks(&self, all: Value) {
        let total = all.as_array().unwrap().len();
        self.answer(TASKS, json!({ "workflow_runs": all, "total_count": total }));
    }

    fn asked(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.folder.0.join("asked")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    fn count(&self, end: &str) -> usize {
        self.asked().iter().filter(|one| one.ends_with(end)).count()
    }

    async fn look_at(&self, url: &str, seen: &[&str]) -> Result<Snapshot, String> {
        let asked = AskedRequest {
            url: url.into(),
            known: serde_json::Map::new(),
            seen: seen.iter().map(|&id| id.to_owned()).collect(),
        };
        let looked = self.gitea.look(&self.gitea.host(url), &[asked]).await;
        let first = looked.into_iter().next().unwrap();
        first.map_err(|failure| failure.to_string())
    }

    async fn look(&self) -> Result<Snapshot, String> {
        self.look_at(URL, &[]).await
    }
}

fn request(more: Value) -> Value {
    let mut request = json!({ "number": 1, "state": "open", "head": { "sha": "abc" } });
    let (Value::Object(all), Value::Object(more)) = (&mut request, more) else {
        panic!("no object");
    };
    all.extend(more);
    request
}

fn checks(snapshot: &Snapshot) -> Vec<(&str, CheckState)> {
    let checks = snapshot.status.checks.iter();
    checks.map(|check| (&*check.id, check.state)).collect()
}

fn ids(snapshot: &Snapshot) -> Vec<&str> {
    snapshot.activity.iter().map(|one| &*one.id).collect()
}

#[test]
fn an_address_is_always_written_in_the_same_way() {
    let gitea = Gitea::default();
    for (address, expected, name) in [
        (
            " https://Codeberg.org/Org/Repo/pulls/042/files?view=split#note ",
            "https://codeberg.org/org/repo/pulls/42",
            "org/repo #42",
        ),
        (
            "http://git.example.com.:3000/apps/Gitea/Org/Repo/PULLS/7/Commits/",
            "http://git.example.com:3000/apps/Gitea/org/repo/pulls/7",
            "git.example.com:3000/apps/Gitea/org/repo #7",
        ),
    ] {
        assert_eq!(gitea.url(address).as_deref(), Ok(expected), "{address}");
        // It stays as it is.
        assert_eq!(gitea.url(expected).as_deref(), Ok(expected));
        assert_eq!(gitea.describe(expected), name);
    }
    assert_eq!(gitea.host(URL), ORIGIN);
    for wrong in [
        "https://codeberg.org/repo/pulls/1",
        "https://codeberg.org/org/repo/issues/1",
        "https://codeberg.org/org/repo/pulls/0",
        "https://codeberg.org/org/repo/pulls/x",
        "https://codeberg.org/org/repo/pulls/2147483648",
        "https://codeberg.org/org/repo/pulls/1/other",
        "https://codeberg.org/a%2Fb/repo/pulls/1",
        "https://codeberg.org/a b/repo/pulls/1",
        "http://codeberg.org/org/repo/pulls/1",
        "https://user:pass@example.com/org/repo/pulls/1",
        "ftp://git.example.com/org/repo/pulls/1",
    ] {
        assert_eq!(gitea.url(wrong), Err(NO_URL.into()), "{wrong}");
    }
}

#[tokio::test]
async fn a_look_reads_the_state_the_checks_and_what_people_did() {
    let tea = Tea::new();
    let page = "https://ci.example.com/1";
    tea.statuses(json!([
        { "id": 1, "status": "success", "context": "lint", "target_url": page },
        { "id": 2, "status": "warning", "target_url": "no address" },
        { "id": 3, "status": "skipped", "target_url": null },
    ]));
    tea.tasks(json!([
        { "id": 1, "name": "a", "head_sha": "abc", "status": "blocked", "workflow_id": "w" },
        { "id": 2, "name": "b", "head_sha": "old", "status": "failure", "workflow_id": "v" },
        { "what": "is this" },
    ]));
    tea.answer(
        COMMENTS,
        json!([
            { "id": 1, "html_url": "https://codeberg.org/c/1", "type": "comment" },
            { "id": 2, "type": "label" },
            { "id": 3 },
        ]),
    );
    tea.answer(
        REVIEWS,
        json!([
            { "id": 1, "state": "APPROVED" },
            { "id": 2, "state": "pending", "comments_count": 1 },
            { "id": 3, "state": "REQUEST_REVIEW" },
            { "id": 4, "state": "COMMENT", "comments_count": 1 },
        ]),
    );
    let lines = "repos/org/repo/pulls/1/reviews/4/comments";
    tea.answer(lines, json!([{ "id": 9 }]));
    let read = tea.look().await.unwrap();
    let Standing {
        state,
        head_sha,
        checks_state,
        review_decision,
        ..
    } = &read.status;
    assert_eq!((*state, &**head_sha), (State::Open, "abc"));
    assert_eq!(
        (*checks_state, review_decision),
        (CheckState::Failed, &None)
    );
    let expected = [
        ("status:1", CheckState::Passed),
        ("status:2", CheckState::Failed),
        ("status:3", CheckState::Neutral),
        ("action:1", CheckState::Pending),
    ];
    assert_eq!(checks(&read), expected);
    let check = |at: usize| {
        let check = &read.status.checks[at];
        (&*check.name, check.url.as_deref())
    };
    assert_eq!(check(0), ("lint", Some(page)));
    assert_eq!(check(1), ("status-2", None));
    let expected = ["comment:1", "comment:3", "review:1", "review:4", "inline:9"];
    assert_eq!(ids(&read), expected);
    let urls: Vec<_> = read.activity.iter().map(|one| &*one.url).collect();
    let expected = [
        "https://codeberg.org/c/1".to_owned(),
        format!("{URL}#issuecomment-3"),
        format!("{URL}#pullrequestreview-1"),
        format!("{URL}#pullrequestreview-4"),
        format!("{URL}#issuecomment-9"),
    ];
    assert_eq!(urls, expected);
    let asked = tea.asked();
    assert_eq!(asked[0], "login list -o json");
    assert_eq!(asked[1], format!("api --login cb -i {REQUEST}"));
    assert_eq!(asked.len(), 7);
}

#[tokio::test]
async fn the_state_is_read_from_giteas_words() {
    let tea = Tea::new();
    let at = "2026-01-01T00:00:00Z";
    for (more, state) in [
        (json!({ "state": "closed" }), State::Closed),
        (json!({ "state": "closed", "merged": true }), State::Merged),
        (json!({ "state": "closed", "merged_at": at }), State::Merged),
        (json!({ "state": "MERGED" }), State::Merged),
    ] {
        tea.request(more);
        assert_eq!(tea.look().await.unwrap().status.state, state);
    }
    tea.request(json!({ "head": { "sha": "" } }));
    let why = "Gitea pull request #1 did not include a head commit SHA.";
    assert_eq!(tea.look().await.unwrap_err(), why);
}

#[tokio::test]
async fn comments_on_lines_are_only_read_again_when_that_can_matter() {
    let tea = Tea::new();
    let lines = "/reviews/5/comments";
    let reviews = |count: u8| {
        let review = json!([{ "id": 5, "state": "APPROVED", "comments_count": count }]);
        tea.answer(REVIEWS, review);
    };
    let says = |id: u8| {
        let path = format!("{REQUEST}{lines}");
        tea.answer(&path, json!([{ "id": id }]));
    };
    reviews(1);
    says(1);
    let all = ["review:5", "inline:1"];
    assert_eq!(ids(&tea.look().await.unwrap()), all);
    // The agents have not got it yet, so it is read again.
    tea.look().await.unwrap();
    assert_eq!(tea.count(lines), 2);
    says(2);
    assert_eq!(ids(&tea.look_at(URL, &all).await.unwrap()), all);
    assert_eq!(tea.count(lines), 2);

    reviews(2);
    let read = tea.look_at(URL, &all).await.unwrap();
    assert_eq!(ids(&read), ["review:5", "inline:2"]);
    let all = ["review:5", "inline:1", "inline:2"];
    says(3);
    tea.request(json!({ "state": "closed" }));
    let read = tea.look_at(URL, &all).await.unwrap();
    assert_eq!(ids(&read), ["review:5", "inline:3"]);
    assert_eq!(tea.count(lines), 4);
}

#[tokio::test]
async fn a_job_that_is_told_twice_counts_once() {
    let run = format!("{ORIGIN}/org/repo/actions/runs/100");
    let other = format!("{ORIGIN}/org/repo/actions/runs/99");
    let jobs = |run: &str| {
        json!([
            { "id": 7, "name": "job", "status": "completed", "conclusion": "failure", "html_url": format!("{run}/jobs/0") },
            { "id": 8, "name": "job", "status": "completed", "conclusion": "success", "html_url": format!("{run}/jobs/1") },
        ])
    };
    let apart = [
        ("status:1", CheckState::Passed),
        ("action:5", CheckState::Failed),
        ("action:6", CheckState::Passed),
    ];
    let whole = [
        ("action-job:7", CheckState::Failed),
        ("action-job:8", CheckState::Passed),
    ];
    for (answer, expected) in [
        (
            Some(json!({ "jobs": jobs(&run), "total_count": 2 })),
            &whole[..],
        ),
        (Some(jobs(&run)), &whole),
        // They are not of this run, or not all of them are there.
        (Some(jobs(&other)), &apart),
        (Some(json!({ "jobs": null, "total_count": 0 })), &apart),
        (None, &apart),
    ] {
        let tea = Tea::new();
        let path = format!("{run}/jobs/1");
        tea.statuses(json!([{ "id": 1, "status": "success", "target_url": path }]));
        tea.tasks(json!([
            { "id": 5, "name": "job", "head_sha": "abc", "status": "failure", "url": run },
            { "id": 6, "name": "job", "head_sha": "abc", "status": "success", "url": run },
        ]));
        let path = "repos/org/repo/actions/runs/100/jobs?limit=50&page=1";
        match answer {
            Some(answer) => tea.answer(path, answer),
            None => tea.says(path, "404 Not Found", &[], json!({})),
        }
        assert_eq!(checks(&tea.look().await.unwrap()), expected);
        // With jobs, it asks again whether the commit is still the newest.
        let count = if expected == whole { 2 } else { 1 };
        assert_eq!(tea.count(REQUEST), count);
    }
}

#[tokio::test]
async fn a_stopped_job_has_not_failed() {
    let run = format!("{ORIGIN}/org/repo/actions/runs/42");
    for (words, state) in [
        ("Has been cancelled", CheckState::Neutral),
        ("Canceled after 5s", CheckState::Neutral),
        ("Failing after 5s", CheckState::Failed),
    ] {
        let tea = Tea::new();
        tea.statuses(json!([
            { "id": 4, "status": "failure", "description": words, "target_url": format!("{run}/jobs/2/") },
        ]));
        let read = tea.look().await.unwrap();
        assert_eq!(checks(&read), [("status:4", state)]);
        assert_eq!(read.status.checks_state, state, "{words}");
    }
}

#[tokio::test]
async fn all_pages_have_to_fit_together() {
    let tea = Tea::new();
    let total = ["X-Total-Count: 52"];
    let first: Vec<_> = (0..50)
        .map(|id| json!({ "id": id, "status": "success" }))
        .collect();
    let page = |page: u8, all: Vec<Value>| {
        let path = STATUSES.replace("page=1", &format!("page={page}"));
        tea.says(&path, "200 OK", &total, json!({ "statuses": all }));
    };
    page(1, first.clone());
    page(
        2,
        [50, 51]
            .map(|id| json!({ "id": id, "status": "success" }))
            .into(),
    );
    let read = tea.look().await.unwrap();
    assert_eq!(read.status.checks.len(), 52);
    assert_eq!(read.status.checks_state, CheckState::Passed);
    assert_eq!(tea.count(REQUEST), 2);
    page(2, vec![first[0].clone()]);
    let why = "Gitea commit status pages overlap. Retry the poll.";
    assert_eq!(tea.look().await.unwrap_err(), why);

    // Reviews that are not sent count, but they are not shown.
    let tea = Tea::new();
    let page = |page: u8, body: Value| {
        let path = REVIEWS.replace("page=1", &format!("page={page}"));
        tea.says(&path, "200 OK", &["X-Total-Count: 2"], body);
    };
    page(1, json!([]));
    page(2, json!([{ "id": 2, "state": "COMMENT" }]));
    assert_eq!(ids(&tea.look().await.unwrap()), ["review:2"]);

    let tea = Tea::new();
    let link = format!("Link: <{ORIGIN}/2>; rel=\"next\", <{ORIGIN}/2>; rel=\"last\"");
    tea.says(COMMENTS, "200 OK", &[&link], json!([{ "id": 1 }]));
    let last = format!("Link: <{ORIGIN}/1>; rel=\"prev\"");
    let path = COMMENTS.replace("page=1", "page=2");
    tea.says(&path, "200 OK", &[&last], json!([{ "id": 2 }]));
    assert_eq!(ids(&tea.look().await.unwrap()), ["comment:1", "comment:2"]);
}

#[tokio::test]
async fn an_answer_about_something_else_does_not_count() {
    let tea = Tea::new();
    let why = "Tea returned a pull request that does not match the watch URL.";
    for more in [
        json!({ "html_url": "https://git.example.com/org/repo/pulls/1" }),
        json!({ "html_url": "https://codeberg.org/org/other/pulls/1" }),
        json!({ "html_url": "https://codeberg.org/below/org/repo/pulls/1" }),
        json!({ "number": 2 }),
    ] {
        tea.request(more);
        assert_eq!(tea.look().await.unwrap_err(), why);
    }
    tea.request(json!({ "html_url": "https://codeberg.org/Org/Repo/pulls/1" }));
    assert!(tea.look().await.is_ok());
}

#[tokio::test]
async fn the_login_is_that_for_exactly_this_address() {
    let tea = Tea::new();
    let origin = "https://git.example.com";
    tea.logins(json!([
        { "name": "", "url": origin },
        { "name": "below", "url": format!("{origin}/apps/gitea/") },
        { "name": "root", "url": format!("{origin}/") },
    ]));
    for (folder, login) in [("", "root"), ("/apps/gitea", "below")] {
        let url = format!("{origin}{folder}/org/repo/pulls/1");
        tea.look_at(&url, &[]).await.unwrap();
        let last = tea.asked().pop().unwrap();
        assert!(
            last.starts_with(&format!("api --login {login} -i ")),
            "{last}"
        );
    }
    let count = tea.asked().len();
    let failed = tea.look().await.unwrap_err();
    assert!(failed.contains("authentication failed"), "{failed}");
    assert_eq!(tea.asked().len(), count + 1);
}

#[tokio::test]
async fn a_host_that_refuses_is_left_alone() {
    let tea = Tea::new();
    let refusal = ["Retry-After: 60"];
    tea.says(TASKS, "429 Too Many Requests", &refusal, json!({}));
    let failed = tea.look().await.unwrap_err();
    let why = format!("Change request polling for {ORIGIN} is rate-limited until ");
    assert!(failed.starts_with(&why), "{failed}");
    assert_eq!(tea.gitea.pause(ORIGIN).unwrap().why, failed);
    assert_eq!(tea.gitea.pace(ORIGIN), Pace::Apart(1));
    // A look that goes on only finds the login.
    let count = tea.asked().len();
    assert_eq!(tea.look().await.unwrap_err(), failed);
    assert_eq!(tea.asked().len(), count + 1);
}

#[tokio::test]
async fn after_a_failure_nothing_more_is_asked() {
    let tea = Tea::new();
    let review = |id: u8| json!({ "id": id, "state": "COMMENT", "comments_count": 1 });
    tea.answer(REVIEWS, (1..=6).map(review).collect::<Vec<_>>().into());
    let why = json!({ "message": "broken" });
    for id in 1..=6 {
        let path = format!("{REQUEST}/reviews/{id}/comments");
        tea.says(&path, "500 Internal Server Error", &[], why.clone());
    }
    let failed = tea.look().await.unwrap_err();
    assert!(failed.starts_with("Gitea API returned HTTP 500 for repos/org/repo/pulls/1/reviews/"));
    assert!(
        failed.ends_with(r#"/comments: {"message":"broken"}"#),
        "{failed}"
    );
    let lines = tea.asked();
    let lines = lines.iter().filter(|one| one.contains("/reviews/"));
    assert!((1..=5).contains(&lines.count()));
}

#[tokio::test]
async fn what_a_host_does_not_have_is_no_failure() {
    let tea = Tea::new();
    tea.says(TASKS, "404 Not Found", &[], json!({}));
    let read = tea.look().await.unwrap();
    assert_eq!(read.status.checks_state, CheckState::Neutral);
    // The headers can come apart from the answer, after a warning.
    std::fs::write(tea.file(REQUEST), request(json!({})).to_string()).unwrap();
    let head = tea
        .folder
        .0
        .join(format!("{} head", tea.file(REQUEST).display()));
    std::fs::write(&head, "NOTE: a proxy\nHTTP/1.1 200 OK\nA: b\n").unwrap();
    assert!(tea.look().await.is_ok());
    std::fs::remove_file(&head).unwrap();
    let failed = tea.look().await.unwrap_err();
    assert!(
        failed.contains("tea api -i did not return an HTTP status line"),
        "{failed}"
    );
    for status in [404, 500] {
        tea.says(REQUEST, &format!("{status} No"), &[], json!("x"));
        let why = format!("Gitea API returned HTTP {status} for {REQUEST}: \"x\"");
        assert_eq!(tea.look().await.unwrap_err(), why);
    }
}
