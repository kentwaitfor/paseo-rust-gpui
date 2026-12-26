//! What a tab shows of one commit while the daemon answers.

use paseo_changes::{CommitDiff, CommitFiles, OpenCommit};
use paseo_client::Failure;
use paseo_client::checkouts::{Commits, Fetched};
use paseo_content::diff::{Body, Change, File};
use paseo_protocol::CheckoutCommitsListResponsePayload as ListAnswer;
use serde_json::json;

fn list(is_on_base: Option<bool>, error: bool) -> Fetched<Commits> {
    let mut commit = json!({
        "sha": "abcdef", "shortSha": "abc", "subject": "Start", "authorName": "A",
        "authorDate": "2026-01-01T00:00:00Z", "isOnRemote": true,
        "files": [
            {"path": "src/a.rs", "additions": 1, "deletions": 2, "status": "renamed"},
            {"path": "blob.bin", "additions": 0, "deletions": 0, "status": "added"},
        ],
    });
    if let Some(is_on_base) = is_on_base {
        commit["isOnBase"] = is_on_base.into();
    }
    let error = error.then(|| json!({"code": "UNKNOWN", "message": "no"}));
    let answer = json!({
        "cwd": "/a", "baseRef": "main", "commits": [commit], "requestId": "1", "error": error,
    });
    let answer: ListAnswer = serde_json::from_value(answer).expect("an answer");
    let mut fetched = Fetched::default();
    match Commits::try_from(&answer) {
        Ok(commits) => fetched.value = Some(commits.into()),
        Err(failure) => fetched.failure = Some(failure),
    }
    fetched
}

/// The daemon has no lines of it.
const EMPTY: Result<Option<File>, Failure> = Ok(None);
const LOST: Result<Option<File>, Failure> = Err(Failure::Closed);

fn read(path: &str) -> Result<Option<File>, Failure> {
    Ok(Some(File {
        path: path.into(),
        old_path: None,
        change: Change::Modified,
        additions: 1,
        deletions: 2,
        body: Body::Hunks(vec![]),
    }))
}

fn listed() -> OpenCommit {
    let mut commit = OpenCommit::new("abcdef");
    commit.tell_list(CommitFiles::of("abcdef", &list(Some(false), false)));
    commit
}

fn paths(commit: &OpenCommit) -> Vec<String> {
    match commit.shown() {
        CommitDiff::Files(files) => files.iter().map(|file| file.path.clone()).collect(),
        other => panic!("there are files, not {other:?}"),
    }
}

#[test]
fn files_come_one_after_the_other_in_their_order() {
    let mut commit = listed();
    assert_eq!(commit.ask(), ["src/a.rs", "blob.bin"]);
    assert_eq!(commit.ask(), [""; 0]);
    assert_eq!(commit.shown(), CommitDiff::Loading);
    commit.tell_file("blob.bin", EMPTY);
    assert_eq!(paths(&commit), ["blob.bin"]);
    commit.tell_file("src/a.rs", read("src/a.rs"));
    assert_eq!(paths(&commit), ["src/a.rs", "blob.bin"]);
}

#[test]
fn a_file_without_lines_is_no_text() {
    let mut commit = listed();
    commit.ask();
    commit.tell_file("blob.bin", EMPTY);
    let CommitDiff::Files(files) = commit.shown() else {
        panic!("there is a file");
    };
    assert_eq!(
        (files[0].change, &files[0].body),
        (Change::Added, &Body::Binary)
    );
}

#[test]
fn one_file_that_fails_hides_the_others_until_it_is_read() {
    let mut commit = listed();
    commit.ask();
    commit.tell_file("src/a.rs", read("src/a.rs"));
    commit.tell_file("blob.bin", LOST);
    assert_eq!(commit.shown(), CommitDiff::Failed);
    // It is not asked for over and over.
    assert_eq!(commit.ask(), [""; 0]);
    assert_eq!(commit.ask_again(), ["blob.bin"]);
    assert_eq!(paths(&commit), ["src/a.rs"]);
    commit.tell_file("blob.bin", LOST);
    assert_eq!(commit.shown(), CommitDiff::Failed);
}

#[test]
fn only_what_had_no_lines_is_read_again() {
    let mut commit = listed();
    commit.ask();
    commit.tell_file("src/a.rs", read("src/a.rs"));
    commit.tell_file("blob.bin", EMPTY);
    assert_eq!(commit.ask_again(), ["blob.bin"]);
    // What was there is shown meanwhile.
    assert_eq!(paths(&commit), ["src/a.rs", "blob.bin"]);
}

#[test]
fn it_says_why_there_are_no_files() {
    let mut commit = OpenCommit::new("abcdef");
    assert_eq!(commit.shown(), CommitDiff::Loading);
    commit.tell_list(CommitFiles::Unsupported);
    assert_eq!(commit.shown(), CommitDiff::Unsupported);
    for (is_on_base, error) in [(None, false), (Some(false), true)] {
        commit.tell_list(CommitFiles::of("abcdef", &list(is_on_base, error)));
        assert_eq!(commit.shown(), CommitDiff::Failed);
    }
    commit.tell_list(CommitFiles::of("012345", &list(Some(false), false)));
    assert_eq!(commit.shown(), CommitDiff::Files(vec![]));
}

#[test]
fn known_files_stay_if_the_commits_cannot_be_read_again() {
    // Also those of a commit that the base has by now.
    let mut commit = OpenCommit::new("abcdef");
    commit.tell_list(CommitFiles::of("abcdef", &list(Some(true), false)));
    commit.ask();
    commit.tell_file("src/a.rs", read("src/a.rs"));
    commit.tell_list(CommitFiles::Loading);
    commit.tell_list(CommitFiles::Failed);
    assert_eq!(paths(&commit), ["src/a.rs"]);
}
