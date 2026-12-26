use std::fmt::Write;

use serde_json::json;

use super::*;
use crate::adapters::files::TestFolder;
use crate::adapters::host_program::HostProgram;
use crate::adapters::program::Launch;

const URL: &str = "https://gitlab.com/Group/below/app/-/merge_requests/42";
const REQUEST: &str = "projects/Group%2Fbelow%2Fapp/merge_requests/42";

/// A `glab` with answers for each part of the API, and settings. It writes down what it was asked.
struct Glab {
    folder: TestFolder,
    gitlab: GitLab,
}

impl Glab {
    fn new() -> Self {
        let folder = TestFolder::new();
        let root = folder.0.to_str().unwrap();
        let lines = format!(
            "cd '{root}'
echo \"$GITLAB_HOST $*\" >> asked
case $1 in
config) cat \"setting $3 $5\" 2>/dev/null; exit 0 ;;
esac
for path; do :; done
file=$(echo \"$GITLAB_HOST $path\" | tr '/' '|')
[ -e \"$file\" ] || {{ echo \"no answer to $path\" >&2; exit 1; }}
cat \"$file\"
[ ! -e \"$file failure\" ] || {{ cat \"$file failure\" >&2; exit 1; }}"
        );
        let script = folder.0.join("glab");
        std::fs::write(&script, lines).unwrap();
        let command = vec!["/bin/sh".to_owned(), script.to_str().unwrap().to_owned()];
        let usual = GitLab::default();
        let gitlab = GitLab {
            program: HostProgram {
                launch: Launch::new("glab", Some(command), Default::default()),
                ..usual.program
            },
            ..usual
        };
        Self { folder, gitlab }
    }

    fn setting(&self, key: &str, host: &str, value: &str) {
        std::fs::write(self.folder.0.join(format!("setting {key} {host}")), value).unwrap();
    }

    fn file(&self, host: &str, path: &str) -> std::path::PathBuf {
        self.folder
            .0
            .join(format!("{host} {path}").replace('/', "|"))
    }

    fn says(&self, host: &str, path: &str, status: &str, headers: &[&str], body: &Value) {
        let mut text = format!("HTTP/2.0 {status}\r\n");
        for header in headers {
            write!(text, "{header}\r\n").unwrap();
        }
        write!(text, "\r\n{body}").unwrap();
        std::fs::write(self.file(host, path), text).unwrap();
    }

    fn answer(&self, path: &str, body: &Value) {
        self.says(CLOUD, path, "200 OK", &[], body);
    }

    /// The last page of a list.
    fn list(&self, path: &str, all: &[Value]) {
        self.answer(&format!("{path}?per_page=100&page=1"), &all.into());
    }

    /// A merge request without anything but these.
    fn request(&self, more: Value) {
        self.answer(REQUEST, &request(more));
        self.list(&format!("{REQUEST}/discussions"), &[]);
    }

    fn notes(&self, notes: &[Value]) {
        let discussion = json!({ "id": "d", "notes": notes });
        self.list(&format!("{REQUEST}/discussions"), &[discussion]);
    }

    fn asked(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.folder.0.join("asked")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    async fn look(&self, url: &str, seen: &[&str]) -> Result<Snapshot, String> {
        let asked = AskedRequest {
            url: url.into(),
            known: serde_json::Map::new(),
            seen: seen.iter().map(|&id| id.to_owned()).collect(),
        };
        let looked = self.gitlab.look(&self.gitlab.host(url), &[asked]).await;
        let first = looked.into_iter().next().unwrap();
        first.map_err(|failure| failure.to_string())
    }
}

fn request(more: Value) -> Value {
    let mut request = json!({ "iid": 42, "state": "opened", "sha": "abc", "web_url": URL });
    let (Value::Object(all), Value::Object(more)) = (&mut request, more) else {
        panic!("no object");
    };
    all.extend(more);
    request
}

fn job(id: u64, status: &str, may_fail: bool) -> Value {
    json!({ "id": id, "name": format!("job {id}"), "status": status, "allow_failure": may_fail })
}

fn checks(snapshot: &Snapshot) -> Vec<(&str, CheckState)> {
    let checks = snapshot.status.checks.iter();
    checks.map(|check| (&*check.id, check.state)).collect()
}

#[test]
fn an_address_is_always_written_in_the_same_way() {
    let gitlab = GitLab::default();
    for (address, expected) in [
        (
            "https://GitLab.com/Group/Below/App/-/merge_requests/042/diffs?view=inline#note_9",
            "https://gitlab.com/Group/Below/App/-/merge_requests/42",
        ),
        (
            " https://gitlab.com/Team/App/merge_requests/7/Pipelines/ ",
            "https://gitlab.com/Team/App/-/merge_requests/7",
        ),
        (
            "http://git.example.com.:8443/a/b/-/MERGE_REQUESTS/1",
            "http://git.example.com:8443/a/b/-/merge_requests/1",
        ),
    ] {
        assert_eq!(gitlab.url(address).as_deref(), Ok(expected), "{address}");
        // It stays as it is.
        assert_eq!(gitlab.url(expected).as_deref(), Ok(expected));
    }
    for wrong in [
        "https://gitlab.com/one/-/merge_requests/1",
        "https://gitlab.com/a/b/-/issues/1",
        "https://gitlab.com/a/b/-/merge_requests/0",
        "https://gitlab.com/a/b/-/merge_requests/x",
        "https://gitlab.com/a/b/-/merge_requests/2147483648",
        "https://gitlab.com/a/../b/-/merge_requests/1",
        "https://gitlab.com/a/b/-/merge_requests/1/other",
        "https://gitlab.com/a/b/-/more/merge_requests/1",
        "https://gitlab.com/a%2Fb/c/-/merge_requests/1",
        "https://gitlab.com/a/b c/-/merge_requests/1",
        "http://gitlab.com/a/b/-/merge_requests/1",
        "https://user:pass@example.com/a/b/-/merge_requests/1",
        "ftp://git.example.com/a/b/-/merge_requests/1",
    ] {
        assert_eq!(gitlab.url(wrong), Err(NO_URL.into()), "{wrong}");
    }
}

#[test]
fn people_read_a_short_name() {
    let gitlab = GitLab::default();
    assert_eq!(gitlab.describe(URL), "Group/below/app !42");
    assert_eq!(gitlab.host(URL), "gitlab.com");
    let own = "https://git.example.com:8443/a/b/-/merge_requests/1";
    assert_eq!(gitlab.describe(own), "git.example.com:8443/a/b !1");
    assert_eq!(gitlab.host(own), "git.example.com:8443");
}

#[tokio::test]
async fn a_look_reads_the_state_the_jobs_and_the_notes() {
    let glab = Glab::new();
    let page = "https://gitlab.com/jobs/1";
    let pipeline = json!({ "id": 5, "project_id": 9, "status": "running" });
    glab.request(json!({ "head_pipeline": pipeline, "target_project_id": 8 }));
    let mut first = job(1, "failed", true);
    first["web_url"] = page.into();
    let mut second = job(2, "running", false);
    second["web_url"] = "no address".into();
    let others = [
        ("success", true),
        ("manual", true),
        ("manual", false),
        ("skipped", false),
    ];
    let others = others
        .iter()
        .zip(3..)
        .map(|((status, may), id)| job(id, status, *may));
    let jobs: Vec<_> = [first, second].into_iter().chain(others).collect();
    glab.list("projects/9/pipelines/5/jobs", &jobs);
    glab.notes(&[
        json!({ "id": 1, "body": "HTTP 429, a rate limit" }),
        json!({ "id": 2, "type": "DiffNote" }),
        json!({ "id": 3, "position": { "new_line": 1 }, "author": null }),
        json!({ "id": 4, "system": true, "body": "assigned to somebody" }),
    ]);
    let read = glab.look(URL, &[]).await.unwrap();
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
        (CheckState::Pending, &None)
    );
    let expected = [
        ("job:1", CheckState::Neutral),
        ("job:2", CheckState::Pending),
        ("job:3", CheckState::Passed),
        ("job:4", CheckState::Neutral),
        ("job:5", CheckState::Pending),
        ("job:6", CheckState::Neutral),
    ];
    assert_eq!(checks(&read), expected);
    let urls = [0, 1].map(|at| read.status.checks[at].url.as_deref());
    assert_eq!(urls, [Some(page), None]);
    let activity: Vec<_> = read
        .activity
        .iter()
        .map(|one| (&*one.id, one.kind))
        .collect();
    let expected = [
        ("comment:1", ActivityKind::Comment),
        ("inline:2", ActivityKind::InlineComment),
        ("inline:3", ActivityKind::InlineComment),
    ];
    assert_eq!(activity, expected);
    assert_eq!(read.activity[0].url, format!("{URL}#note_1"));
    let asked = glab.asked();
    let expected = [
        REQUEST.to_owned(),
        "projects/9/pipelines/5/jobs?per_page=100&page=1".into(),
        format!("{REQUEST}/discussions?per_page=100&page=1"),
    ];
    let expected = expected.map(|path| format!("{CLOUD} api --hostname {CLOUD} -i {path}"));
    assert_eq!(asked, expected);
}

#[tokio::test]
async fn an_approval_comes_with_the_count_when_it_is_new() {
    let glab = Glab::new();
    glab.request(json!({}));
    let note = |id: u64, body: &str, author: Value| json!({ "id": id, "system": true, "body": body, "author": author });
    glab.notes(&[
        note(
            1,
            "approved this merge request",
            json!({ "username": "ann" }),
        ),
        note(
            2,
            "Unapproved this merge request",
            json!({ "username": " ", "name": "@bob" }),
        ),
        note(
            3,
            "reset approvals from @ann by pushing to the branch",
            Value::Null,
        ),
    ]);
    let messages = |read: Snapshot| {
        let all = read.activity.into_iter();
        all.map(|one| one.message.unwrap()).collect::<Vec<_>>()
    };
    let expected = |count: &str| {
        [
            format!("Merge request approved by @ann{count}: {URL}#note_1"),
            format!("Merge request approval removed by @bob{count}: {URL}#note_2"),
            format!("Merge request approvals reset{count}: {URL}#note_3"),
        ]
    };
    // Without an answer about the count, the news is still complete.
    assert_eq!(messages(glab.look(URL, &[]).await.unwrap()), expected(""));
    let count = json!({ "approvals_required": 2, "approvals_left": 1 });
    glab.answer(&format!("{REQUEST}/approvals"), &count);
    let read = glab.look(URL, &["approval-note:1"]).await.unwrap();
    assert_eq!(messages(read), expected(" (1/2 approvals)"));

    let count = glab.asked().len();
    let seen = ["approval-note:1", "approval-note:2", "approval-note:3"];
    assert_eq!(messages(glab.look(URL, &seen).await.unwrap()), expected(""));
    assert_eq!(glab.asked().len(), count + 2);
}

#[tokio::test]
async fn the_state_is_read_from_gitlabs_words() {
    let glab = Glab::new();
    let at = "2026-01-01T00:00:00Z";
    for (more, state) in [
        (json!({ "state": "locked" }), State::Open),
        (json!({ "state": "merged" }), State::Merged),
        (json!({ "state": "closed" }), State::Closed),
        (json!({ "state": "closed", "merged_at": at }), State::Merged),
    ] {
        glab.request(more);
        assert_eq!(glab.look(URL, &[]).await.unwrap().status.state, state);
    }
    glab.request(json!({ "sha": "", "diff_refs": { "head_sha": "def" } }));
    assert_eq!(glab.look(URL, &[]).await.unwrap().status.head_sha, "def");
    glab.request(json!({ "sha": null }));
    let why = "GitLab merge request !42 did not include a head commit SHA.";
    assert_eq!(glab.look(URL, &[]).await.unwrap_err(), why);
}

#[tokio::test]
async fn a_failed_pipeline_always_has_a_check_that_shows_it() {
    let glab = Glab::new();
    let page = "https://gitlab.com/pipelines/5";
    let pipeline = json!({ "id": 5, "status": "failed", "web_url": page });
    glab.request(json!({ "head_pipeline": pipeline, "target_project_id": 8 }));
    let path = "projects/8/pipelines/5";
    let (jobs, bridges) = (format!("{path}/jobs"), format!("{path}/bridges"));
    let first = |path: &str| format!("{path}?per_page=100&page=1");
    glab.list(&jobs, &[job(1, "success", false)]);
    glab.list(&bridges, &[job(2, "failed", false)]);
    let read = glab.look(URL, &[]).await.unwrap();
    let expected = [
        ("job:1", CheckState::Passed),
        ("bridge:2", CheckState::Failed),
    ];
    assert_eq!(checks(&read), expected);

    glab.says(CLOUD, &first(&bridges), "404 Not Found", &[], &json!({}));
    let read = glab.look(URL, &[]).await.unwrap();
    let expected = [
        ("job:1", CheckState::Passed),
        ("pipeline:5", CheckState::Failed),
    ];
    assert_eq!(checks(&read), expected);

    glab.says(CLOUD, &first(&jobs), "403 Forbidden", &[], &json!({}));
    let read = glab.look(URL, &[]).await.unwrap();
    assert_eq!(checks(&read), expected[1..]);
    let check = &read.status.checks[0];
    assert_eq!(
        (&*check.name, check.url.as_deref()),
        ("Pipeline #5", Some(page))
    );

    glab.says(
        CLOUD,
        &first(&jobs),
        "500 Internal Server Error",
        &[],
        &json!({}),
    );
    let failed = glab.look(URL, &[]).await.unwrap_err();
    assert!(
        failed.starts_with("GitLab CLI command failed: glab api "),
        "{failed}"
    );
}

#[tokio::test]
async fn all_pages_have_to_fit_together() {
    let glab = Glab::new();
    glab.request(json!({ "head_pipeline": { "id": 5, "project_id": 9, "status": "running" } }));
    let path = |page: u8| format!("projects/9/pipelines/5/jobs?per_page=100&page={page}");
    let says = |page: u8, next: &str, id: u64| {
        let next = format!("X-Next-Page: {next}");
        let jobs = json!([job(id, "running", false)]);
        glab.says(CLOUD, &path(page), "200 OK", &[&next], &jobs);
    };
    says(1, "3", 1);
    says(3, "", 2);
    let read = glab.look(URL, &[]).await.unwrap();
    assert_eq!(read.status.checks.len(), 2);
    // More than one page takes time, so it asks again whether the pipeline is still the same.
    let requests = glab
        .asked()
        .into_iter()
        .filter(|line| line.ends_with(REQUEST));
    assert_eq!(requests.count(), 2);
    says(3, "1", 2);
    let failed = glab.look(URL, &[]).await.unwrap_err();
    assert_eq!(failed, "GitLab returned an invalid pagination header.");

    // Without the header, a full page has another one after it.
    let jobs: Vec<_> = (0..100).map(|id| job(id, "running", false)).collect();
    glab.answer(&path(1), &jobs.into());
    glab.answer(&path(2), &json!([job(100, "running", false)]));
    assert_eq!(glab.look(URL, &[]).await.unwrap().status.checks.len(), 101);
}

#[tokio::test]
async fn an_answer_about_something_else_does_not_count() {
    let glab = Glab::new();
    for (more, why) in [
        (
            json!({ "web_url": "https://gitlab.com:444/Group/below/app/-/merge_requests/42" }),
            "GitLab returned a merge request from a different web origin: https://gitlab.com:444",
        ),
        (
            json!({ "web_url": "https://gitlab.com/Group/app/-/merge_requests/42" }),
            "GitLab returned a merge request from a different project.",
        ),
        (
            json!({ "iid": 43 }),
            "GitLab returned a different merge request number.",
        ),
        (
            json!({ "web_url": "nowhere" }),
            "Could not read glab response: unexpected response format",
        ),
    ] {
        glab.request(more);
        assert_eq!(glab.look(URL, &[]).await.unwrap_err(), why);
    }
}

#[tokio::test]
async fn a_host_that_refuses_is_left_alone() {
    let glab = Glab::new();
    glab.says(
        CLOUD,
        REQUEST,
        "429 Too Many Requests",
        &["Retry-After: 60"],
        &json!({}),
    );
    let failed = glab.look(URL, &[]).await.unwrap_err();
    let why = "Change request polling for gitlab.com is rate-limited until ";
    assert!(failed.starts_with(why), "{failed}");
    assert_eq!(glab.gitlab.pause(CLOUD).unwrap().why, failed);
    assert_eq!(glab.gitlab.pace(CLOUD), Pace::Apart(1));
    // A look that goes on asks nothing more.
    assert_eq!(glab.look(URL, &[]).await.unwrap_err(), failed);
    assert_eq!(glab.asked().len(), 1);

    // `glab` can also fail with it, with the headers or only in its own words.
    for (printed, said) in [
        (
            "HTTP/2.0 429 Too Many Requests\r\nRetry-After: 60\r\n\r\n{}",
            "failed",
        ),
        ("", "glab: Too Many Requests"),
    ] {
        let glab = Glab::new();
        let file = glab.file(CLOUD, REQUEST);
        std::fs::write(&file, printed).unwrap();
        std::fs::write(format!("{} failure", file.display()), said).unwrap();
        let failed = glab.look(URL, &[]).await.unwrap_err();
        assert!(failed.starts_with(why), "{failed}");
    }
}

#[tokio::test]
async fn a_look_ends_before_it_leaves_a_host_alone_that_still_answers() {
    let glab = Glab::new();
    glab.request(json!({}));
    let reset = Timestamp::now().as_second() + 90;
    let headers = [
        "RateLimit-Remaining: 1",
        &format!("RateLimit-Reset: {reset}"),
    ];
    glab.says(CLOUD, REQUEST, "200 OK", &headers, &request(json!({})));
    assert!(glab.look(URL, &[]).await.is_ok());
    assert_eq!(glab.gitlab.pause(CLOUD).unwrap().until.as_second(), reset);
    assert_eq!(glab.gitlab.pace(CLOUD), Pace::Apart(2));
}

#[tokio::test]
async fn gitlab_can_be_below_the_address_of_its_host() {
    let url = "https://git.example.com/apps/gitlab/team/app/-/merge_requests/42";
    let host = "git.example.com";
    let path = "projects/team%2Fapp/merge_requests/42";
    for (key, value) in [
        ("subfolder", "/apps/gitlab/"),
        ("api_host", "git.example.com/apps/gitlab"),
        ("api_host", "https://git.example.com/apps/gitlab/"),
    ] {
        let glab = Glab::new();
        glab.setting(key, host, value);
        glab.says(
            host,
            path,
            "200 OK",
            &[],
            &request(json!({ "web_url": url })),
        );
        let list = format!("{path}/discussions?per_page=100&page=1");
        glab.says(host, &list, "200 OK", &[], &json!([]));
        assert_eq!(glab.look(url, &[]).await.map(|_| ()), Ok(()), "{value}");
    }
}

#[tokio::test]
async fn the_sign_in_can_be_for_the_host_with_its_port_or_without() {
    let url = "https://git.example.com:3443/a/b/-/merge_requests/42";
    let (bare, whole) = ("git.example.com", "git.example.com:3443");
    let path = "projects/a%2Fb/merge_requests/42";
    let list = format!("{path}/discussions?per_page=100&page=1");
    let answers = |glab: &Glab, host: &str| {
        glab.says(
            host,
            path,
            "200 OK",
            &[],
            &request(json!({ "web_url": url })),
        );
        glab.says(host, &list, "200 OK", &[], &json!([]));
    };
    let calls = |glab: &Glab| {
        let asked = glab.asked().into_iter();
        asked
            .filter(|line| line.contains(" api "))
            .collect::<Vec<_>>()
    };

    let glab = Glab::new();
    glab.setting("api_host", whole, whole);
    answers(&glab, whole);
    glab.look(url, &[]).await.unwrap();
    let expected = [path, &list].map(|path| format!("{whole} api -i {path}"));
    assert_eq!(calls(&glab), expected);

    let expected = [path, &list].map(|path| format!("{bare} api --hostname {bare} -i {path}"));
    let glab = Glab::new();
    answers(&glab, bare);
    glab.look(url, &[]).await.unwrap();
    assert_eq!(calls(&glab), expected);

    for status in ["401 Unauthorized", "403 Forbidden", "404 Not Found"] {
        let glab = Glab::new();
        glab.setting("api_host", whole, whole);
        glab.says(whole, path, status, &[], &json!({}));
        answers(&glab, bare);
        glab.look(url, &[]).await.unwrap();
        assert_eq!(calls(&glab)[1..], expected, "{status}");
    }
}

#[tokio::test]
async fn a_missing_sign_in_is_told() {
    let glab = Glab::new();
    glab.says(CLOUD, REQUEST, "401 Unauthorized", &[], &json!({}));
    let failed = glab.look(URL, &[]).await.unwrap_err();
    assert_eq!(failed, "GitLab CLI authentication failed");
}
